use std::collections::HashMap;

/// Preview tessellation / feature fidelity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreviewQuality {
    /// Low subdivision; denser solids deferred to Near. Package-less / Fast glTF → AABB.
    #[default]
    Fast,
    /// Denser solid tessellation; load glTF meshes from package assets.
    Near,
}

impl PreviewQuality {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "fast" => Some(Self::Fast),
            "near" => Some(Self::Near),
            _ => None,
        }
    }

    pub fn cylinder_segments(self) -> u32 {
        match self {
            Self::Fast => 16,
            Self::Near => 48,
        }
    }

    pub fn sphere_segments(self) -> (u32, u32) {
        match self {
            Self::Fast => (16, 10),
            Self::Near => (48, 24),
        }
    }

    pub fn torus_segments(self) -> (u32, u32) {
        match self {
            Self::Fast => (10, 32),
            Self::Near => (20, 64),
        }
    }

    /// Supersample factor for the rasterizer (1 = off).
    /// Fast skips SSAA for thumbnails; Near uses 2× (4× was ~16× pixels).
    pub fn ssaa_factor(self) -> u32 {
        match self {
            Self::Fast => 1,
            Self::Near => 2,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PreviewOptions {
    pub quality: PreviewQuality,
    pub width: u32,
    pub height: u32,
    /// RGBA background (0–255).
    pub background: [u8; 4],
    /// External params as raw strings (parsed like core literals).
    pub params: HashMap<String, String>,
    pub model: Option<String>,
}

impl Default for PreviewOptions {
    fn default() -> Self {
        Self {
            quality: PreviewQuality::Fast,
            width: 512,
            height: 512,
            // Soft cool gray (less “blank white” when content is thin)
            background: [232, 236, 241, 255],
            params: HashMap::new(),
            model: None,
        }
    }
}
