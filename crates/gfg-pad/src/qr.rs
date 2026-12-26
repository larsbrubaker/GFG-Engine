//! A QR code as plain modules, for the game to draw itself. Builds for the desktop and the
//! browser alike.

/// A QR code as modules: `size` × `size`, row-major from the top-left, `true` for dark.
/// It has no quiet zone: leave four modules of light around it when drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QrCode {
    /// Modules per side: 21 + 4 × (version − 1).
    pub size: usize,
    /// `size * size` modules; `dark[y * size + x]`.
    pub dark: Vec<bool>,
}

impl QrCode {
    /// Encodes `text` (medium error correction), or an error when it is too long for a QR code.
    pub fn encode(text: &str) -> Result<QrCode, String> {
        let code = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium)
            .map_err(|e| format!("cannot encode a QR code: {e:?}"))?;
        let size = usize::try_from(code.size()).map_err(|e| e.to_string())?;
        let side = code.size();
        let dark = (0..side)
            .flat_map(|y| (0..side).map(move |x| (x, y)))
            .map(|(x, y)| code.get_module(x, y))
            .collect();
        Ok(QrCode { size, dark })
    }

    /// Whether the module at column `x`, row `y` is dark; light outside the code.
    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        x < self.size && y < self.size && self.dark[y * self.size + x]
    }
}
