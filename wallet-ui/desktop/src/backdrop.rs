use eframe::{egui, egui_glow, glow};
use glow::HasContext as _;
use std::sync::Arc;

/// Soften the app pixels that egui has already drawn. The modal is painted later,
/// on a higher layer. Only the locked, cleared UI is ever passed to this effect.
pub(super) fn blur(painter: &egui::Painter, rect: egui::Rect) {
    painter.add(egui::PaintCallback {
        rect,
        callback: Arc::new(egui_glow::CallbackFn::new(|info, painter| {
            let [width, height] = info.screen_size_px.map(|value| value as i32);
            if width < 16 || height < 16 || painter.gl().version().major < 3 {
                return;
            }
            let divisor = if info.pixels_per_point >= 1.5 { 32 } else { 16 };
            // SAFETY: egui invokes this callback on its render thread with the GL
            // context current. Scratch objects stay in that context and are released
            // before returning. The current framebuffer and render state are restored.
            unsafe {
                soften(
                    painter.gl(),
                    painter.intermediate_fbo(),
                    width,
                    height,
                    divisor,
                )
            };
        })),
    });
}

/// Repeated bilinear halves average neighboring pixels. Scaling the resulting
/// image back to window size softens edges without retaining a window snapshot.
unsafe fn soften(
    gl: &glow::Context,
    source: Option<glow::Framebuffer>,
    width: i32,
    height: i32,
    divisor: i32,
) {
    // SAFETY: The caller owns the active rendering context for this pass.
    unsafe {
        let previous_read = gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING);
        let previous_draw = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
        let previous_buffer = gl.get_parameter_renderbuffer(glow::RENDERBUFFER_BINDING);
        let scissor = gl.is_enabled(glow::SCISSOR_TEST);
        gl.disable(glow::SCISSOR_TEST);
        let mut targets = Vec::with_capacity(5);
        let mut from = source;
        let mut from_size = (width, height);
        let mut step = 2;
        while step <= divisor {
            let size = (
                (width / step).clamp(1, 2048),
                (height / step).clamp(1, 2048),
            );
            let Ok(framebuffer) = gl.create_framebuffer() else {
                break;
            };
            let Ok(buffer) = gl.create_renderbuffer() else {
                gl.delete_framebuffer(framebuffer);
                break;
            };
            targets.push((framebuffer, buffer));
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(buffer));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, size.0, size.1);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(framebuffer));
            gl.framebuffer_renderbuffer(
                glow::DRAW_FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::RENDERBUFFER,
                Some(buffer),
            );
            if gl.check_framebuffer_status(glow::DRAW_FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
                break;
            }
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, from);
            gl.blit_framebuffer(
                0,
                0,
                from_size.0,
                from_size.1,
                0,
                0,
                size.0,
                size.1,
                glow::COLOR_BUFFER_BIT,
                glow::LINEAR,
            );
            from = Some(framebuffer);
            from_size = size;
            step *= 2;
        }
        if from != source {
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, from);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, source);
            gl.blit_framebuffer(
                0,
                0,
                from_size.0,
                from_size.1,
                0,
                0,
                width,
                height,
                glow::COLOR_BUFFER_BIT,
                glow::LINEAR,
            );
        }
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, previous_read);
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, previous_draw);
        gl.bind_renderbuffer(glow::RENDERBUFFER, previous_buffer);
        for (framebuffer, buffer) in targets.into_iter().rev() {
            gl.delete_framebuffer(framebuffer);
            gl.delete_renderbuffer(buffer);
        }
        if scissor {
            gl.enable(glow::SCISSOR_TEST);
        }
    }
}
