// Standalone geometry fixture for the GPUI input patch.
type Pixels = f32;
fn px(n: f32) -> Pixels {
    n
}
struct Pos {
    x: Pixels,
}
struct Glyph {
    index: usize,
    position: Pos,
}
struct Run {
    glyphs: Vec<Glyph>,
}
struct ShapedLine {
    text: String,
    len: usize,
    width: Pixels,
    runs: Vec<Run>,
}
include!("rtl-caret.rs");
fn line(text: &str, order: &[usize]) -> ShapedLine {
    let glyphs = order
        .iter()
        .enumerate()
        .map(|(i, &index)| Glyph {
            index,
            position: Pos { x: i as f32 },
        })
        .collect();
    ShapedLine {
        text: text.into(),
        len: text.len(),
        width: order.len() as f32,
        runs: vec![Run { glyphs }],
    }
}
#[test]
fn persian_caret_advances_left() {
    let text = "پیام تستی";
    let indices: Vec<_> = text.char_indices().rev().map(|(i, _)| i).collect();
    let stops = bidi_stops(&line(text, &indices)).unwrap();
    assert!(stops.windows(2).all(|p| p[0].1 > p[1].1));
    assert_eq!(stops.last(), Some(&(text.len(), 0.)));
}
#[test]
fn english_stays_native_and_mixed_text_ends_right() {
    assert!(bidi_stops(&line("test", &[0, 1, 2, 3])).is_none());
    let text = "a تست b";
    let stops = bidi_stops(&line(text, &[0, 1, 6, 4, 2, 8, 9])).unwrap();
    assert_eq!(stops.last(), Some(&(text.len(), 7.)));
}
