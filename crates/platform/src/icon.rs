//! Program icons as plain pixels.

use crate::handle::wide;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Icon {
    pub width: u32,
    pub height: u32,
    /// Red, green, blue, alpha; rows from top to bottom.
    pub rgba: Vec<u8>,
}

/// The first icon in a program file, at the size asked for.
pub fn of_program(path: &str, size: u32) -> Option<Icon> {
    let mut name = [0u16; 260];
    let text = wide(path);
    name.get_mut(..text.len())?.copy_from_slice(&text);
    let mut icons = [HICON::default()];
    // SAFETY: the name is zero-terminated and one icon slot is passed.
    let n = unsafe { PrivateExtractIconsW(&name, 0, size as i32, size as i32, Some(&mut icons), None, 0) };
    if n == 0 || n == u32::MAX || icons[0].is_invalid() {
        return None;
    }
    let icon = pixels(icons[0]);
    // SAFETY: we own the icon and are done with it.
    let _ = unsafe { DestroyIcon(icons[0]) };
    icon
}

fn pixels(icon: HICON) -> Option<Icon> {
    let mut info = ICONINFO::default();
    // SAFETY: the icon is valid and `info` receives two bitmaps we own.
    unsafe { GetIconInfo(icon, &mut info) }.ok()?;
    let result = (|| {
        let mut bitmap = BITMAP::default();
        // SAFETY: the size matches the structure.
        let n = unsafe { GetObjectW(info.hbmColor.into(), size_of::<BITMAP>() as i32, Some(&mut bitmap as *mut _ as *mut _)) };
        let (w, h) = (bitmap.bmWidth, bitmap.bmHeight);
        if n == 0 || !(1..=256).contains(&w) || !(1..=256).contains(&h) {
            return None;
        }
        let mut rgba = bits(info.hbmColor, w, h)?;
        if rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            // An old icon without transparency of its own: use its mask.
            let mask = bits(info.hbmMask, w, h)?;
            for (p, m) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(mask.as_chunks::<4>().0) {
                p[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
        rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
        Some(Icon { width: w as u32, height: h as u32, rgba })
    })();
    // SAFETY: GetIconInfo gave us both bitmaps to delete.
    unsafe {
        let _ = DeleteObject(info.hbmColor.into());
        let _ = DeleteObject(info.hbmMask.into());
    }
    result
}

/// The bitmap as 32-bit BGRA, top row first.
fn bits(bitmap: HBITMAP, w: i32, h: i32) -> Option<Vec<u8>> {
    let mut data = vec![0u8; (w * h * 4) as usize];
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: -h,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let mut info = BITMAPINFO { bmiHeader: header, ..Default::default() };
    // SAFETY: `data` has room for `h` rows of `w` pixels of 4 bytes.
    let rows = unsafe {
        let dc = CreateCompatibleDC(None);
        let rows = GetDIBits(dc, bitmap, 0, h as u32, Some(data.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        rows
    };
    (rows == h).then_some(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_has_an_icon_and_a_missing_file_has_none() {
        let icon = of_program(r"C:\Windows\explorer.exe", 32).unwrap();
        assert_eq!((icon.width, icon.height, icon.rgba.len()), (32, 32, 4096));
        assert!(icon.rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
        assert!(icon.rgba.as_chunks::<4>().0.iter().any(|p| p[3] == 0));
        assert!(of_program(r"C:\no such file.exe", 32).is_none());
    }
}
