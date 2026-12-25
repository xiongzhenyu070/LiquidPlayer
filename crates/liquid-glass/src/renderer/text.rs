use super::types::{CachedTextBuffer, TextCacheKey, TextLabel};
use super::LiquidRenderer;
use glyphon::{
    Attrs, Buffer as TextBuffer, Color as GlyphonColor, Family, FontSystem, Metrics, Shaping,
    SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Weight,
};
use std::collections::HashMap;
use wgpu::{Device, Queue};

impl LiquidRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare_text_layer(
        font_system: &mut FontSystem,
        swash_cache: &mut SwashCache,
        text_atlas: &mut TextAtlas,
        glyphon_viewport: &Viewport,
        renderer: &mut TextRenderer,
        text_cache: &mut HashMap<TextCacheKey, CachedTextBuffer>,
        frame_counter: u64,
        family: &Family<'_>,
        device: &Device,
        queue: &Queue,
        sw_w: u32,
        sw_h: u32,
        labels: &[&TextLabel],
    ) {
        if labels.is_empty() {
            return;
        }

        let mut keys: Vec<TextCacheKey> = Vec::with_capacity(labels.len());
        for lbl in labels.iter() {
            let key = TextCacheKey {
                text: lbl.text.clone(),
                font_size_bits: lbl.font_size.max(8.0).to_bits(),
                line_height_bits: lbl.line_height.max(10.0).to_bits(),
                max_w_bits: lbl.max_w.max(16.0).to_bits(),
                max_h_bits: lbl.max_h.max(12.0).to_bits(),
                bold: lbl.bold,
                centered: lbl.centered,
            };
            if let Some(entry) = text_cache.get_mut(&key) {
                entry.last_used_frame = frame_counter;
            } else {
                let mut buf = TextBuffer::new(
                    font_system,
                    Metrics::new(lbl.font_size.max(8.0), lbl.line_height.max(10.0)),
                );
                buf.set_size(Some(lbl.max_w.max(16.0)), Some(lbl.max_h.max(12.0)));
                let mut attrs = Attrs::new().family(*family);
                if lbl.bold {
                    attrs = attrs.weight(Weight::SEMIBOLD);
                }
                let align = if lbl.centered {
                    Some(glyphon::cosmic_text::Align::Center)
                } else {
                    None
                };
                buf.set_text(&lbl.text, &attrs, Shaping::Advanced, align);
                buf.shape_until_scroll(font_system, false);
                text_cache.insert(
                    key.clone(),
                    CachedTextBuffer {
                        buffer: buf,
                        last_used_frame: frame_counter,
                    },
                );
            }
            keys.push(key);
        }

        let mut areas = Vec::with_capacity(labels.len());
        for (i, lbl) in labels.iter().enumerate() {
            let bounds = match lbl.clip_bounds {
                Some([l, t, r, b]) => TextBounds {
                    left: l,
                    top: t,
                    right: r,
                    bottom: b,
                },
                None => TextBounds {
                    left: 0,
                    top: 0,
                    right: sw_w as i32,
                    bottom: sw_h as i32,
                },
            };
            areas.push(TextArea {
                buffer: &text_cache[&keys[i]].buffer,
                left: lbl.x,
                top: lbl.y,
                scale: 1.0,
                bounds,
                default_color: GlyphonColor::rgba(
                    lbl.color[0],
                    lbl.color[1],
                    lbl.color[2],
                    lbl.color[3],
                ),
                custom_glyphs: &[],
            });
        }

        let _ = renderer.prepare(
            device,
            queue,
            font_system,
            text_atlas,
            glyphon_viewport,
            areas,
            swash_cache,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::TextCacheKey;
    use std::collections::HashMap;

    #[test]
    fn text_cache_key_is_stable_across_index_shifts() {
        let mut map: HashMap<TextCacheKey, u64> = HashMap::new();
        let k1 = TextCacheKey {
            text: "Card A".to_string(),
            font_size_bits: 13.5_f32.to_bits(),
            line_height_bits: 19.0_f32.to_bits(),
            max_w_bits: 200.0_f32.to_bits(),
            max_h_bits: 22.0_f32.to_bits(),
            bold: true,
            centered: false,
        };
        let k2 = TextCacheKey {
            text: "Card B".to_string(),
            ..k1.clone()
        };
        map.insert(k1.clone(), 1);
        map.insert(k2.clone(), 2);
        // Even if Card A scrolls out of view, Card B hits by key without reshaping.
        assert_eq!(map.get(&k2), Some(&2));
        map.retain(|_, frame| *frame >= 2);
        assert!(map.get(&k1).is_none());
        assert_eq!(map.get(&k2), Some(&2));
    }
}
