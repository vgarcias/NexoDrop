//! Núcleo de NexoDrop. No depende de la interfaz: comunica lo que ocurre
//! mediante eventos, de modo que las pruebas pueden usar dos nodos completos.

pub mod connection_manager;
pub mod device_discovery;
pub mod device_identity;
pub mod file_manager;
pub mod firewall;
pub mod i18n;
pub mod integrity;
pub mod network_monitor;
pub mod node;
pub mod protocol;
pub mod security;
pub mod settings;
pub mod transfer_engine;
