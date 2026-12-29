//! Todo lo que toca el disco: lista de lo que se envía, validación de lo que
//! llega, temporales y colocación final.

use crate::{
    protocol::{FileMeta, Offer},
    settings::Duplicates,
};
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const MAX_FILES: usize = 100_000;
const MAX_DEPTH: usize = 64;
const TMP_DIR: &str = ".nexodrop-tmp";

// ---------- Envío ----------

#[derive(Debug, Default)]
pub struct Manifest {
    /// Ruta real en este equipo de cada elemento de `files`.
    pub sources: Vec<PathBuf>,
    pub files: Vec<FileMeta>,
    pub dirs: Vec<String>,
    pub total: u64,
    /// Nombre de cada elemento que la persona arrastró.
    pub top: Vec<String>,
}

/// Recorre lo arrastrado. No sigue enlaces dentro de las carpetas: podrían
/// apuntar fuera de lo que la persona quiso compartir.
pub fn build_manifest(paths: &[PathBuf]) -> Result<Manifest, String> {
    let mut m = Manifest::default();
    let mut tops = HashSet::new();
    for path in paths {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("No se puede compartir «{}»: elige una carpeta o un archivo concreto.", path.display()))?;
        let meta = fs::metadata(path).map_err(|e| format!("No se puede leer «{name}»: {}", explain(&e)))?;
        let mut top = name.to_string();
        let mut n = 2;
        while !tops.insert(top.to_lowercase()) {
            top = numbered(name, n);
            n += 1;
        }
        m.top.push(top.clone());
        let mut stack = vec![(path.clone(), top, meta)];
        while let Some((abs, rel, meta)) = stack.pop() {
            check_rel(&rel).map_err(|e| format!("«{rel}» no se puede enviar: {e}"))?;
            if meta.is_dir() {
                m.dirs.push(rel.clone());
                let entries = fs::read_dir(&abs).map_err(|e| format!("No se puede leer «{rel}»: {}", explain(&e)))?;
                for entry in entries {
                    let entry = entry.map_err(|e| format!("No se puede leer «{rel}»: {}", explain(&e)))?;
                    let meta = entry.metadata().map_err(|e| format!("No se puede leer «{rel}»: {}", explain(&e)))?;
                    if meta.file_type().is_symlink() {
                        continue;
                    }
                    let child = entry
                        .file_name()
                        .into_string()
                        .map_err(|_| format!("Hay un nombre de archivo no válido dentro de «{rel}»."))?;
                    stack.push((entry.path(), format!("{rel}/{child}"), meta));
                }
            } else {
                m.total += meta.len();
                m.sources.push(abs);
                m.files.push(FileMeta { path: rel, size: meta.len(), modified: millis(meta.modified().ok()) });
            }
            if m.files.len() > MAX_FILES {
                return Err(format!("Son más de {MAX_FILES} archivos. Comprímelos o envíalos en varias veces."));
            }
        }
    }
    if m.files.is_empty() && m.dirs.is_empty() {
        return Err("No hay nada que enviar.".into());
    }
    Ok(m)
}

fn millis(t: Option<SystemTime>) -> Option<u64> {
    t?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_millis() as u64)
}

// ---------- Validación de lo que llega ----------

fn check_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() || name == "." || name == ".." {
        return Err("ruta no permitida");
    }
    if name.encode_utf16().count() > 255 {
        return Err("nombre demasiado largo");
    }
    if name.chars().any(|c| c.is_control() || r#"<>:"|?*\/"#.contains(c)) {
        return Err("caracteres no permitidos en Windows");
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err("termina en punto o espacio");
    }
    // Windows reserva estos nombres con cualquier extensión: `NUL.txt` es NUL.
    let stem = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let numbered = |p: &str| {
        stem.strip_prefix(p).is_some_and(|r| {
            let mut c = r.chars();
            matches!((c.next(), c.next()), (Some('1'..='9' | '¹' | '²' | '³'), None))
        })
    };
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT") {
        return Err("nombre reservado por Windows");
    }
    Ok(())
}

pub fn check_rel(rel: &str) -> Result<(), &'static str> {
    if rel.split('/').count() > MAX_DEPTH {
        return Err("demasiadas carpetas anidadas");
    }
    rel.split('/').try_for_each(check_name)
}

/// Comprueba la oferta completa y devuelve el tamaño total.
pub fn check_offer(offer: &Offer) -> Result<u64, String> {
    if offer.transfer_id.len() != 32 || !offer.transfer_id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("identificador no válido".into());
    }
    if offer.files.len() > MAX_FILES || offer.dirs.len() > MAX_FILES {
        return Err("demasiados archivos".into());
    }
    if offer.files.is_empty() && offer.dirs.is_empty() {
        return Err("no contiene nada".into());
    }
    let mut total = 0u64;
    let mut files = HashSet::new();
    for f in &offer.files {
        check_rel(&f.path).map_err(|e| format!("«{}»: {e}", f.path.escape_debug()))?;
        total = total.checked_add(f.size).filter(|t| *t < i64::MAX as u64).ok_or("tamaño no válido")?;
        if !files.insert(f.path.to_lowercase()) {
            return Err("hay archivos repetidos".into());
        }
    }
    let mut dirs = HashSet::new();
    for d in &offer.dirs {
        check_rel(d).map_err(|e| format!("«{}»: {e}", d.escape_debug()))?;
        dirs.insert(d.to_lowercase());
    }
    // Un mismo nombre no puede ser a la vez archivo y carpeta.
    for path in files.iter().chain(&dirs) {
        let mut p = path.as_str();
        if dirs.contains(p) && files.contains(p) {
            return Err("estructura de carpetas no válida".into());
        }
        while let Some((parent, _)) = p.rsplit_once('/') {
            if files.contains(parent) {
                return Err("estructura de carpetas no válida".into());
            }
            p = parent;
        }
    }
    Ok(total)
}

// ---------- Recepción ----------

pub fn join_rel(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |p, c| p.join(c))
}

pub fn conflicts(root: &Path, files: &[FileMeta]) -> Vec<usize> {
    (0..files.len()).filter(|i| fs::symlink_metadata(join_rel(root, &files[*i].path)).is_ok()).collect()
}

/// Crea las carpetas una a una. Si alguna es un enlace o unión, se detiene:
/// escribiría fuera de la carpeta de destino.
pub fn ensure_dirs(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let mut here = root.to_path_buf();
    for part in rel.split('/').filter(|p| !p.is_empty()) {
        here.push(part);
        match fs::symlink_metadata(&here) {
            Ok(m) if m.file_type().is_symlink() => return Err(format!("«{part}» es un enlace a otra ubicación")),
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err(format!("ya existe un archivo llamado «{part}»")),
            Err(_) => match fs::create_dir(&here) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(explain(&e)),
                _ => {}
            },
        }
    }
    Ok(here)
}

/// Mueve un temporal ya verificado a su sitio.
pub fn place(tmp: &Path, root: &Path, meta: &FileMeta, policy: Duplicates) -> Result<(), String> {
    if let Some(ms) = meta.modified {
        // Conservar la fecha es deseable, no imprescindible.
        let when = UNIX_EPOCH + Duration::from_millis(ms.min(253_402_300_799_000));
        let _ = fs::OpenOptions::new().write(true).open(tmp).and_then(|f| f.set_modified(when));
    }
    let (dir, name) = meta.path.rsplit_once('/').unwrap_or(("", &meta.path));
    let dir = ensure_dirs(root, dir)?;
    if policy == Duplicates::Replace {
        return fs::rename(tmp, dir.join(name)).map_err(|e| explain(&e));
    }
    for n in 1.. {
        let target = dir.join(if n == 1 { name.to_string() } else { numbered(name, n) });
        // Reservar el nombre evita pisar un archivo creado en este instante.
        match fs::OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(f) => {
                drop(f);
                return fs::rename(tmp, &target).map_err(|e| {
                    let _ = fs::remove_file(&target);
                    explain(&e)
                });
            }
            Err(_) if fs::symlink_metadata(&target).is_ok() => continue,
            Err(e) => return Err(explain(&e)),
        }
    }
    unreachable!()
}

fn numbered(name: &str, n: u32) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem} ({n}).{ext}"),
        _ => format!("{name} ({n})"),
    }
}

/// Carpeta temporal dentro del destino: mismo disco, así mover es inmediato.
pub fn make_tmp(root: &Path, transfer_id: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(root)?;
    let base = root.join(TMP_DIR);
    fs::create_dir_all(&base)?;
    hide(&base);
    let dir = base.join(transfer_id);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn remove_tmp(dir: &Path) {
    let _ = fs::remove_dir_all(dir);
    if let Some(base) = dir.parent().filter(|b| b.ends_with(TMP_DIR)) {
        let _ = fs::remove_dir(base); // solo si ha quedado vacía
    }
}

/// Restos de un cierre inesperado.
pub fn clean_leftovers(root: &Path) {
    let _ = fs::remove_dir_all(root.join(TMP_DIR));
}

fn wide(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain([0]).collect()
}

fn hide(p: &Path) {
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::*};
    let w = wide(p);
    // SAFETY: `w` termina en cero y vive durante la llamada.
    let _ = unsafe { SetFileAttributesW(PCWSTR(w.as_ptr()), FILE_ATTRIBUTE_HIDDEN) };
}

pub fn free_space(dir: &Path) -> Option<u64> {
    use windows::{core::PCWSTR, Win32::Storage::FileSystem::GetDiskFreeSpaceExW};
    let existing = dir.ancestors().find(|p| p.is_dir())?;
    let w = wide(existing);
    let mut free = 0u64;
    // SAFETY: `w` termina en cero; `free` es válido durante la llamada.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// Errores de disco en palabras corrientes.
pub fn explain(e: &io::Error) -> String {
    match e.raw_os_error() {
        Some(112) => return "no queda espacio en el disco".into(),
        Some(32 | 33) => return "otro programa lo está usando".into(),
        _ => {}
    }
    match e.kind() {
        io::ErrorKind::NotFound => "ya no existe".into(),
        io::ErrorKind::PermissionDenied => "no tienes permiso".into(),
        _ => e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(files: &[&str], dirs: &[&str]) -> Offer {
        Offer {
            v: 1,
            transfer_id: "0".repeat(32),
            name: "a".into(),
            user: "b".into(),
            files: files.iter().map(|p| FileMeta { path: p.to_string(), size: 1, modified: None }).collect(),
            dirs: dirs.iter().map(|d| d.to_string()).collect(),
        }
    }

    #[test]
    fn dangerous_paths_are_refused() {
        for bad in [
            "../a", "a/../../b", "/a", "a//b", "C:/a", "C:a", "a\\b", "a:stream", "NUL", "nul.txt", "COM1", "lpt9.log",
            "a.", "a ", "a\u{0}b", "a\nb", "", ".", "a/.", "x?", "CON .txt",
        ] {
            assert!(check_offer(&offer(&[bad], &[])).is_err(), "{bad:?}");
            assert!(check_offer(&offer(&["ok"], &[bad])).is_err(), "carpeta {bad:?}");
        }
        for ok in ["año/ñandú & 日本 🎉.txt", ".gitignore", "a..b", "COM10", "console.log", "it's (1).tar.gz"] {
            assert!(check_offer(&offer(&[ok], &[])).is_ok(), "{ok:?}");
        }
    }

    #[test]
    fn inconsistent_offers_are_refused() {
        assert!(check_offer(&offer(&["a.txt", "A.TXT"], &[])).is_err());
        assert!(check_offer(&offer(&["a", "a/b"], &[])).is_err());
        assert!(check_offer(&offer(&["a"], &["a"])).is_err());
        assert!(check_offer(&offer(&["a"], &["A/b"])).is_err());
        assert!(check_offer(&offer(&[], &[])).is_err());
        let mut o = offer(&["a"], &[]);
        o.transfer_id = format!("../{}", "0".repeat(29));
        assert!(check_offer(&o).is_err());
        let mut o = offer(&["a", "b"], &[]);
        o.files[0].size = u64::MAX;
        assert!(check_offer(&o).is_err());
    }

    #[test]
    fn duplicates_never_overwrite_unless_asked() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path();
        let meta = FileMeta { path: "s/a.txt".into(), size: 1, modified: Some(1_600_000_000_000) };
        for text in ["1", "2", "3"] {
            fs::write(root.join("t"), text).unwrap();
            place(&root.join("t"), root, &meta, Duplicates::Rename).unwrap();
        }
        assert_eq!(fs::read_to_string(root.join("s/a.txt")).unwrap(), "1");
        assert_eq!(fs::read_to_string(root.join("s/a (3).txt")).unwrap(), "3");
        assert_eq!(millis(fs::metadata(root.join("s/a.txt")).unwrap().modified().ok()), meta.modified);
        fs::write(root.join("t"), "4").unwrap();
        place(&root.join("t"), root, &meta, Duplicates::Replace).unwrap();
        assert_eq!(fs::read_to_string(root.join("s/a.txt")).unwrap(), "4");
    }

    #[test]
    fn junction_inside_destination_is_not_followed() {
        let (d, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let link = d.path().join("fotos");
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(outside.path())
            .output()
            .unwrap();
        assert!(ok.status.success());
        assert!(ensure_dirs(d.path(), "fotos/sub").is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[test]
    fn same_name_from_two_folders_is_kept_apart() {
        let d = tempfile::tempdir().unwrap();
        for s in ["x", "y"] {
            fs::create_dir(d.path().join(s)).unwrap();
            fs::write(d.path().join(s).join("a.txt"), s).unwrap();
        }
        let m = build_manifest(&[d.path().join("x/a.txt"), d.path().join("y/a.txt")]).unwrap();
        assert_eq!(m.top, ["a.txt", "a (2).txt"]);
    }
}
