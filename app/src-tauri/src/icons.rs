use base64::Engine;

/// The icon of a program as a PNG data URL.
pub fn data_url(path: &str) -> Option<String> {
    let icon = sluice_platform::icon::of_program(path, 32)?;
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, icon.width, icon.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.write_header().ok()?.write_image_data(&icon.rgba).ok()?;
    Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn makes_a_png() {
        assert!(super::data_url(r"C:\Windows\explorer.exe").unwrap().starts_with("data:image/png;base64,iVBOR"));
        assert_eq!(super::data_url(r"C:\missing.exe"), None);
    }
}
