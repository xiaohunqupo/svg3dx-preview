use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("svg3dx-core: {0}")]
    Core(#[from] svg3dx_core::Error),
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("png encode: {0}")]
    Png(String),
    #[error("gltf: {0}")]
    Gltf(String),
    #[error("{0}")]
    Message(String),
}
