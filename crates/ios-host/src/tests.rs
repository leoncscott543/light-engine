use super::*;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use serde_json::Value;
use std::thread;
use std::time::{Duration, Instant};

struct Host(*mut LightIosHost);

impl Host {
    fn new() -> Self {
        let host = light_ios_create();
        assert!(!host.is_null());
        Self(host)
    }

    fn frame(&mut self) -> Value {
        // SAFETY: This test owns the live handle and releases each frame exactly once.
        unsafe {
            let raw = light_ios_frame(self.0, 120, 36);
            assert!(!raw.is_null());
            let result = serde_json::from_slice(CStr::from_ptr(raw).to_bytes());
            light_ios_string_free(raw);
            result.unwrap()
        }
    }

    fn key(&mut self, key: &str) -> bool {
        let key = CString::new(key).unwrap();
        // SAFETY: The live host and key allocation outlive this call.
        unsafe { light_ios_key(self.0, key.as_ptr()) }
    }

    fn screen(&self) -> u8 {
        // SAFETY: This test serializes access to the live host.
        unsafe { light_ios_screen(self.0) }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // SAFETY: The test owns the live handle.
        unsafe { light_ios_destroy(self.0) };
    }
}

fn lines(frame: &Value) -> Vec<String> {
    let columns = frame["columns"].as_u64().unwrap() as usize;
    let rows = frame["rows"].as_u64().unwrap() as usize;
    let mut cells = vec![vec![" "; columns]; rows];
    for cell in frame["cells"].as_array().unwrap() {
        let x = cell["x"].as_u64().unwrap() as usize;
        let y = cell["y"].as_u64().unwrap() as usize;
        cells[y][x] = cell["text"].as_str().unwrap();
    }
    cells.into_iter().map(|row| row.concat()).collect()
}

fn tap_label(host: &mut Host, label: &str) {
    let (row, column) = lines(&host.frame())
        .iter()
        .enumerate()
        .find_map(|(row, line)| {
            line.find(label)
                .map(|index| (row, line[..index].chars().count()))
        })
        .unwrap_or_else(|| panic!("expected a visible label: {label:?}"));

    // SAFETY: The live handle and coordinates belong to the frame above.
    assert!(unsafe { light_ios_tap(host.0, column as u16, row as u16) });
}

#[test]
fn native_preview_opens_mock_lab_and_finishes_benchmark() {
    let mut host = Host::new();
    assert_eq!(host.screen(), 0);
    let launch = host.frame();
    assert_eq!(launch["columns"], 120);
    assert_eq!(launch["rows"], 36);
    let launch_lines = lines(&launch);
    assert!(
        launch_lines
            .iter()
            .any(|line| line.contains("LIGHT ENGINE"))
    );
    tap_label(&mut host, "Let there be light");
    assert_eq!(host.screen(), 1);
    let mock = host.frame();
    assert!(lines(&mock).iter().any(|line| line.contains("MOCK")));
    assert!(host.key("3"));
    assert_eq!(host.frame()["editing_query"], false);
    tap_label(&mut host, "› ");
    assert_eq!(host.frame()["editing_query"], true);
    assert!(host.key("Escape"));
    assert_eq!(host.frame()["editing_query"], false);
    assert!(host.key("4"));
    let benchmark = host.frame();
    assert!(
        lines(&benchmark)
            .iter()
            .any(|line| line.contains("Benchmarks (7)"))
    );
    assert!(host.key("r"));

    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let progress = lines(&host.frame());
        if progress
            .iter()
            .any(|line| line.contains("finished") && line.contains("100/100"))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "benchmark did not finish: {progress:?}"
        );
        thread::sleep(Duration::from_millis(10));
    }

    assert!(host.key("q"));
    assert_eq!(host.screen(), 2);
    assert!(!host.key("Enter"));
}

#[test]
fn abi_handles_null_invalid_input_and_independent_frame_lifetimes() {
    let missing = ptr::null_mut();
    // SAFETY: Null handles are permitted by the ABI.
    unsafe {
        light_ios_destroy(missing);
        assert_eq!(light_ios_screen(missing), 2);
        assert!(!light_ios_key(missing, ptr::null()));
        assert!(!light_ios_tap(missing, 0, 0));
        assert!(!light_ios_scroll(missing, true));
        assert!(light_ios_frame(missing, 120, 36).is_null());
        light_ios_string_free(ptr::null_mut());
    }

    let mut host = Host::new();
    assert!(!host.key("unsupported key"));
    // SAFETY: The test owns the live handle and separately owns the returned JSON.
    unsafe {
        assert!(!light_ios_key(host.0, ptr::null()));
        assert!(!light_ios_tap(host.0, 0, 0));
        assert!(light_ios_frame(host.0, 0, 36).is_null());
        assert!(light_ios_frame(host.0, 120, MAX_ROWS + 1).is_null());
        let json = light_ios_frame(host.0, 120, 36);
        assert!(!json.is_null());
        assert!(!light_ios_tap(host.0, 120, 0));
        drop(host);
        assert!(
            CStr::from_ptr(json)
                .to_str()
                .unwrap()
                .contains("\"columns\":120")
        );
        light_ios_string_free(json);
    }
}

#[test]
fn frame_preserves_unicode_color_and_styled_spaces() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, 3, 1));
    buffer.set_string(
        0,
        0,
        "∑",
        Style::default()
            .fg(Color::Rgb(15, 30, 45))
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
    );
    buffer.set_string(1, 0, " ", Style::default().bg(Color::Indexed(196)));
    let frame: Value = serde_json::from_slice(&frame::encode(&buffer, false).unwrap()).unwrap();
    let cells = frame["cells"].as_array().unwrap();
    assert_eq!(cells.len(), 2);
    assert_eq!(cells[0]["text"], "∑");
    assert_eq!(cells[0]["fg"], "#0F1E2D");
    assert_eq!(cells[0]["bg"], Value::Null);
    assert_eq!(cells[0]["bold"], true);
    assert_eq!(cells[0]["underline"], true);
    assert_eq!(cells[1]["x"], 1);
    assert_eq!(cells[1]["text"], " ");
    assert_eq!(cells[1]["bg"], "#FF0000");
}
