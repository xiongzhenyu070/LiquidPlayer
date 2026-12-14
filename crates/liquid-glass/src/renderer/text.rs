use super::types::{TextCacheKey, TextLabel};
use super::LiquidRenderer;
use glyphon::{
    Attrs, Buffer as TextBuffer, Color as GlyphonColor, Family, FontSystem, Metrics, Shaping,
    SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Weight,
};
use wgpu::{Device, Queue};

impl LiquidRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare_text_layer(
        font_system: &mut FontSystem,
        swash_cache: &mut SwashCache,
        text_atlas: &mut TextAtlas,
        glyphon_viewport: &Viewport,
        renderer: &mut TextRenderer,
        text_pool: &mut Vec<TextBuffer>,
        text_cache: &mut Vec<TextCacheKey>,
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
        while text_pool.len() < labels.len() {
            text_pool.push(TextBuffer::new(font_system, Metrics::new(14.0, 20.0)));
        }

        for (i, lbl) in labels.iter().enumerate() {
            let key = TextCacheKey {
                text: lbl.text.clone(),
                font_size_bits: lbl.font_size.max(8.0).to_bits(),
                line_height_bits: lbl.line_height.max(10.0).to_bits(),
                max_w_bits: lbl.max_w.max(16.0).to_bits(),
                max_h_bits: lbl.max_h.max(12.0).to_bits(),
                bold: lbl.bold,
                centered: lbl.centered,
            };
            let needs_recreate = text_cache.get(i) != Some(&key);
            if needs_recreate {
                let buf = &mut text_pool[i];
                buf.set_metrics(Metrics::new(
                    lbl.font_size.max(8.0),
                    lbl.line_height.max(10.0),
                ));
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
                if i < text_cache.len() {
                    text_cache[i] = key;
                } else {
                    text_cache.push(key);
                }
            }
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
                buffer: &text_pool[i],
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
