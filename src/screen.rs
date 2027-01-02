//! Temporary 400 x 300 commissioning frame, kept out of the ambient dashboard.
use anyhow::{Result, ensure};
use qrcode::{Color, QrCode};
use std::fmt::Write;

pub fn render(code: &str, wifi: bool, grid: bool) -> Result<String> {
    let matrix = QrCode::new(code.as_bytes())?;
    let n = matrix.width();
    let digest = blake3::hash(code.as_bytes()).to_hex();
    let verify = &digest[..8];
    let scale = 280 / (n + 8);
    ensure!(scale >= 3, "code too large for panel");
    if grid {
        return Ok(format!(
            "{verify}\n{}",
            matrix
                .render::<char>()
                .quiet_zone(true)
                .dark_color('1')
                .light_color('0')
                .module_dimensions(1, 1)
                .build()
        ));
    }
    let mut path = String::new();
    for y in 0..n {
        for x in 0..n {
            if matrix[(x, y)] == Color::Dark {
                write!(path, "M{x} {y}h1v1h-1z")?;
            }
        }
    }
    let origin = (288 - scale * n) / 2;
    let label = if wifi { "Wi-Fi" } else { "Home" };
    let action = if wifi { "Share Wi-Fi" } else { "Verify" };
    let caption = if wifi { "Step 1" } else { verify };
    Ok(format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300" viewBox="0 0 400 300">
<rect width="400" height="300" fill="white"/>
<path fill="black" shape-rendering="crispEdges" transform="translate({origin} {}) scale({scale})" d="{path}"/>
<g fill="black" font-family="sans-serif" font-size="15"><text x="286" y="60">Atlify Home</text>
<text x="286" y="100" font-size="23" font-weight="bold">{label}</text>
<text x="286" y="147">Scan in</text><text x="286" y="168">Heim</text>
<text x="286" y="214">{action}</text><text x="286" y="240" font-size="18" font-family="monospace">{caption}</text></g></svg>"##,
        origin + 6
    ))
}
