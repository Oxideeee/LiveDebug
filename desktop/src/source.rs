use std::io::Read;
use std::path::Path;

fn excerpt(path: &Path, line: usize) -> Result<String, &'static str> {
    const LIMIT: u64 = 4 * 1024 * 1024;
    if line == 0 || !path.is_absolute() || !path.is_file() {
        return Err("找不到声明文件，请检查本机源码路径");
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|_| "无法读取声明文件")?;
    if bytes.len() as u64 > LIMIT || bytes.contains(&0) {
        return Err("仅支持不超过 4 MiB 的源码文本");
    }
    let source = String::from_utf8_lossy(&bytes);
    let mut result = String::new();
    let mut found = false;
    for (i, text) in source
        .lines()
        .enumerate()
        .skip(line.saturating_sub(11))
        .take(21)
    {
        let number = i + 1;
        let marker = if number == line {
            found = true;
            "▶"
        } else {
            " "
        };
        let snippet: String = text.chars().take(512).collect();
        let end = if snippet.len() < text.len() {
            "…"
        } else {
            ""
        };
        result.push_str(&format!("{marker} {number:5}  {snippet}{end}\n"));
    }
    found
        .then_some(result)
        .ok_or("声明行超出文件范围，请检查源码与 ELF 版本")
}

pub fn source_preview(path: &str, line: u32) -> String {
    excerpt(Path::new(path), line as usize).unwrap_or_else(str::to_owned)
}

#[test]
fn preview_marks_exact_line_and_bounds_context() {
    let path = std::env::temp_dir().join(format!("ld-preview-{}.c", std::process::id()));
    std::fs::write(
        &path,
        (1..=40).map(|i| format!("变量{i}\r\n")).collect::<String>(),
    )
    .unwrap();
    let text = excerpt(&path, 20).unwrap();
    assert_eq!(text.lines().count(), 21);
    assert_eq!(text.lines().nth(10), Some("▶    20  变量20"));
    assert!(excerpt(&path, 0).is_err());
    assert!(excerpt(&path, 41).is_err());
    std::fs::write(&path, b"binary\0").unwrap();
    assert!(excerpt(&path, 1).is_err());
    std::fs::remove_file(&path).unwrap();
    assert!(excerpt(&path, 1).is_err());
}
