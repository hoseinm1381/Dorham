// DirectWrite supplies visual x coordinates and logical UTF-8 cluster offsets.
// Prefer the trailing edge of the preceding cluster at a direction change.
fn bidi_stops(line: &ShapedLine) -> Option<Vec<(usize, Pixels)>> {
    if !line.text.chars().any(|c| matches!(c as u32, 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff)) {
        return None;
    }
    let bidi = unicode_bidi::BidiInfo::new(line.text.as_ref(), None);
    let mut glyphs: Vec<_> = line.runs.iter().flat_map(|run| run.glyphs.iter())
        .filter(|g| g.index < line.len)
        .map(|g| (g.index, g.position.x)).collect();
    if glyphs.is_empty() { return None; }
    glyphs.sort_by(|a,b| f32::from(a.1).total_cmp(&f32::from(b.1)));
    let mut clusters = std::collections::BTreeMap::new();
    for (i,&(index,left)) in glyphs.iter().enumerate() {
        let right = glyphs.get(i+1).map_or(line.width, |g| g.1);
        clusters.entry(index).or_insert((left,right)).1 = right;
    }
    let mut stops = Vec::with_capacity(clusters.len()+1);
    let mut trailing = px(0.);
    for (index,(left,right)) in clusters {
        let rtl = bidi.levels.get(index)?.is_rtl();
        let leading = if rtl {right} else {left};
        stops.push((index,if stops.is_empty() {leading} else {trailing}));
        trailing = if rtl {left} else {right};
    }
    stops.push((line.len,trailing));
    Some(stops)
}
