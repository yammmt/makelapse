use serde::{Deserialize, Serialize};
use std::{
    ffi::{CStr, CString, c_char},
    fs,
    path::{Path, PathBuf},
};

unsafe extern "C" {
    fn photo_info(path: *const c_char) -> *mut c_char;
    fn free_info(info: *mut c_char);
    fn render_photo(path: *const c_char, w: usize, h: usize, pixels: *mut u8) -> bool;
}

#[derive(Debug, Deserialize, Default)]
pub struct Photo {
    pub width: usize,
    pub height: usize,
    pub make: Option<String>,
    pub model: Option<String>,
    pub date: Option<String>,
    pub offset: Option<String>,
    pub location: Option<String>,
}

fn name(path: &Path) -> Result<CString, String> {
    CString::new(path.to_str().ok_or("ファイル名を読み取れません")?).map_err(|e| e.to_string())
}

fn inspect(path: &Path) -> Result<Photo, String> {
    let input = name(path)?;
    // SAFETY: the path is NUL-terminated and the returned allocation is freed once.
    unsafe {
        let ptr = photo_info(input.as_ptr());
        if ptr.is_null() {
            return Err(format!("画像を読み込めません。{}", path.display()));
        }
        let info = serde_json::from_slice(CStr::from_ptr(ptr).to_bytes());
        free_info(ptr);
        info.map_err(|e| format!("{} ({e})", path.display()))
    }
}

pub fn render(path: &Path, [w, h]: [usize; 2], pixels: &mut [u8]) -> Result<(), String> {
    let input = name(path)?;
    if w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(pixels.len()) {
        return Err("画像サイズが不正です".into());
    }
    // SAFETY: ImageIO writes exactly w * h BGRA pixels synchronously.
    if unsafe { render_photo(input.as_ptr(), w, h, pixels.as_mut_ptr()) } {
        Ok(())
    } else {
        Err(format!("画像を変換できません。{}", path.display()))
    }
}

#[derive(Serialize)]
pub struct Sequence {
    #[serde(skip)]
    pub files: Vec<PathBuf>,
    #[serde(skip)]
    pub first: Photo,
    pub count: usize,
    pub original: [usize; 2],
    pub hd: [usize; 2],
    pub output: PathBuf,
    pub mixed: bool,
    pub gps: bool,
}

fn files_in(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if matches!(
            ext.as_str(),
            "jpg" | "jpeg" | "heic" | "png" | "tif" | "tiff"
        ) && !entry.file_name().to_string_lossy().starts_with('.')
            && entry.file_type().map_err(|e| e.to_string())?.is_file()
        {
            files.push(path);
        }
    }
    files
        .sort_by(|a, b| natord::compare(&a.to_string_lossy(), &b.to_string_lossy()).then(a.cmp(b)));
    Ok(files)
}

fn hd_size([w, h]: [usize; 2]) -> [usize; 2] {
    let scale = 540.0 / w.min(h) as f64;
    [w, h].map(|side| (side as f64 * scale).round() as usize * 2)
}

pub fn scan(folder: &Path) -> Result<Sequence, String> {
    let files = files_in(folder)?;
    let first = inspect(files.first().ok_or("対象の画像が見つかりません")?)?;
    let original = [first.width, first.height];
    let mut mixed = false;
    for file in &files[1..] {
        let photo = inspect(file)?;
        if [photo.width, photo.height] != original {
            if photo.width as u64 * first.height as u64 != photo.height as u64 * first.width as u64
            {
                return Err(format!("縦横比が先頭画像と異なります。{}", file.display()));
            }
            mixed = true;
        }
    }
    let mut output = folder.as_os_str().to_os_string();
    output.push(".mov");
    Ok(Sequence {
        count: files.len(),
        files,
        original,
        hd: hd_size(original),
        output: output.into(),
        mixed,
        gps: first.location.is_some(),
        first,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_aspect_and_rounds_to_even() {
        assert_eq!(hd_size([4024, 6048]), [1080, 1624]);
        assert_eq!(hd_size([6000, 4000]), [1620, 1080]);
        assert_eq!(hd_size([1080, 1920]), [1080, 1920]);
    }
    #[test]
    fn decodes_pixels_and_handles_dotted_folder_names() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("test.01");
        fs::create_dir(&folder).unwrap();
        fs::copy("icons/icon.png", folder.join("1.png")).unwrap();
        let seq = scan(&folder).unwrap();
        assert_eq!(seq.output, dir.path().join("test.01.mov"));
        assert_eq!(seq.count, 1);
        let mut buf = vec![0; 64 * 64 * 4];
        render(&seq.files[0], [64, 64], &mut buf).unwrap();
        assert!(buf.as_chunks::<4>().0.iter().any(|px| px[0] > 0));
    }

    #[test]
    fn sorts_only_visible_photos_in_direct_children() {
        let dir = tempfile::tempdir().unwrap();
        for f in [
            "10.JPG",
            "2.png",
            "1.HEIC",
            "20.tiff",
            "30.tif",
            "31.jpeg",
            ".hidden.jpg",
            "x.mov",
        ] {
            fs::write(dir.path().join(f), []).unwrap();
        }
        fs::create_dir(dir.path().join("4.png")).unwrap();
        let files = files_in(dir.path()).unwrap();
        assert_eq!(
            files
                .iter()
                .map(|p| p.file_name().unwrap().to_str().unwrap())
                .collect::<Vec<_>>(),
            ["1.HEIC", "2.png", "10.JPG", "20.tiff", "30.tif", "31.jpeg"]
        );
        assert!(scan(dir.path()).is_err());
    }
}
