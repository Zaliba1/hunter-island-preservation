/*
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/.
 */
//! Utilities for presenting frames to the window using an abstract OpenGL ES
//! implementation.

use super::gles11_raw as gles11; // constants and types only
use super::GLES;
use crate::matrix::Matrix;
use std::time::{Duration, Instant};

/// Configure the host's presentation texture after binding it. Guest textures
/// keep their own sampling state.
pub unsafe fn set_presentation_filter(gles: &mut dyn GLES, nearest: bool) {
    let filter = if nearest {
        gles11::NEAREST
    } else {
        gles11::LINEAR
    };
    for parameter in [gles11::TEXTURE_MIN_FILTER, gles11::TEXTURE_MAG_FILTER] {
        gles.TexParameteri(gles11::TEXTURE_2D, parameter, filter as _);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpscaleMode {
    #[default]
    Bilinear,
    Fsr,
    FsrSharpened,
    Anime4K,
    Fsrcnnx,
}

/// The upstream CNN shaders specify a minimum enlargement in both dimensions.
pub(crate) fn neural_enlargement_fits(mode: UpscaleMode, source: (u32, u32),
                                       viewport: (u32, u32, u32, u32), rotation: Matrix<2>) -> bool {
    let size = if rotation.columns()[0][0].abs() < 0.5 { (source.1, source.0) } else { source };
    let threshold = if mode == UpscaleMode::Anime4K { 1.2 } else { 1.3 };
    viewport.2 as f64 > size.0 as f64 * threshold && viewport.3 as f64 > size.1 as f64 * threshold
}

impl UpscaleMode {
    #[cfg(not(target_os = "android"))]
    pub fn next(self) -> Self {
        match self {
            Self::Bilinear => Self::Fsr,
            Self::Fsr => Self::FsrSharpened,
            Self::FsrSharpened => Self::Anime4K,
            Self::Anime4K => Self::Fsrcnnx,
            Self::Fsrcnnx => Self::Bilinear,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bilinear => "Bilinear",
            Self::Fsr => "FSR 1.2",
            Self::FsrSharpened => "FSR 1.2 + RCAS",
            Self::Anime4K => "Anime4K CNN x2 S",
            Self::Fsrcnnx => "FSRCNNX x2 8-0-4-1",
        }
    }
}

pub struct FpsCounter {
    time: std::time::Instant,
    frames: u32,
}
impl FpsCounter {
    pub fn start() -> Self {
        FpsCounter {
            time: Instant::now(),
            frames: 0,
        }
    }

    pub fn count_frame(&mut self, label: std::fmt::Arguments<'_>) {
        self.frames += 1;
        let now = Instant::now();
        let duration = now - self.time;
        if duration >= Duration::from_secs(1) {
            self.time = now;
            echo!(
                "touchHLE: {} FPS: {:.2}",
                label,
                std::mem::take(&mut self.frames) as f32 / duration.as_secs_f32()
            );
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameNotice {
    Filter,
    Speed(u8), // quarter steps
}

/// Present the latest frame (e.g. the app's splash screen or rendering
/// output), provided as a texture bound to `GL_TEXTURE_2D`, by drawing it on
/// the window. It may be rotated, scaled and/or letterboxed as necessary. The
/// virtual cursor is also drawn if it should be currently visible.
///
/// The provided context must be current.
pub unsafe fn present_frame(
    gles: &mut dyn GLES,
    viewport: (u32, u32, u32, u32),
    rotation_matrix: Matrix<2>,
    virtual_cursor_visible_at: Option<(f32, f32, bool)>,
    upscale: Option<(UpscaleMode, (u32, u32))>,
    notice: Option<FrameNotice>,
) {
    // While this is a generic utility, it is closely tied to
    // crate::frameworks::opengles::eagl::present_renderbuffer, which handles
    // backing up and restoring OpenGL ES state that this function might touch,
    // so these need to be updated in tandem.

    use gles11::types::*;

    // Draw the quad
    gles.Viewport(
        viewport.0 as _,
        viewport.1 as _,
        viewport.2 as _,
        viewport.3 as _,
    );
    gles.ClearColor(0.0, 0.0, 0.0, 1.0);
    gles.Clear(gles11::COLOR_BUFFER_BIT | gles11::DEPTH_BUFFER_BIT | gles11::STENCIL_BUFFER_BIT);
    gles.BindBuffer(gles11::ARRAY_BUFFER, 0);
    let vertices: [f32; 12] = [
        -1.0, -1.0, -1.0, 1.0, 1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0,
    ];
    gles.EnableClientState(gles11::VERTEX_ARRAY);
    gles.VertexPointer(2, gles11::FLOAT, 0, vertices.as_ptr() as *const GLvoid);
    let tex_coords: [f32; 12] = [0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    gles.EnableClientState(gles11::TEXTURE_COORD_ARRAY);
    gles.TexCoordPointer(2, gles11::FLOAT, 0, tex_coords.as_ptr() as *const GLvoid);
    let matrix = Matrix::<4>::from(&rotation_matrix);
    gles.MatrixMode(gles11::TEXTURE);
    gles.LoadMatrixf(matrix.columns().as_ptr() as *const _);
    gles.Enable(gles11::TEXTURE_2D);
    let upscaled = upscale.and_then(|(mode, (width, height))| {
        let (_, _, output_width, output_height) = viewport;
        let (oriented_width, oriented_height) = if rotation_matrix.columns()[0][0].abs() < 0.5 {
            (height, width)
        } else {
            (width, height)
        };
        if mode != UpscaleMode::Bilinear
            && width > 0
            && height > 0
            && output_width >= oriented_width
            && output_height >= oriented_height
            && (output_width > oriented_width || output_height > oriented_height)
        {
            gles.draw_upscaled_quad(mode, (width, height), viewport, rotation_matrix)
        } else {
            None
        }
    });
    if upscaled.is_none() {
        gles.DrawArrays(gles11::TRIANGLES, 0, 6);
    }
    match notice {
        Some(FrameNotice::Filter) if upscale.is_some() => {
            gles.draw_notice(upscaled.unwrap_or(UpscaleMode::Bilinear).label(), viewport);
        }
        Some(FrameNotice::Speed(q)) => {
            gles.draw_notice(&format!("{:.2}x", f64::from(q) / 4.0), viewport);
        }
        _ => {}
    }
    // clean this up so we don't need to worry about it in e.g. Core Animation
    gles.LoadIdentity();

    // Display virtual cursor
    if let Some((x, y, pressed)) = virtual_cursor_visible_at {
        let (vx, vy, vw, vh) = viewport;
        let x = x - vx as f32;
        let y = y - vy as f32;

        gles.DisableClientState(gles11::TEXTURE_COORD_ARRAY);
        gles.Disable(gles11::TEXTURE_2D);

        gles.Enable(gles11::BLEND);
        gles.BlendFunc(gles11::ONE, gles11::ONE_MINUS_SRC_ALPHA);
        gles.Color4f(0.0, 0.0, 0.0, if pressed { 2.0 / 3.0 } else { 1.0 / 3.0 });

        let radius = 10.0;

        let mut vertices = vertices;
        for i in (0..vertices.len()).step_by(2) {
            vertices[i] = (vertices[i] * radius + x) / (vw as f32 / 2.0) - 1.0;
            vertices[i + 1] = 1.0 - (vertices[i + 1] * radius + y) / (vh as f32 / 2.0);
        }
        gles.VertexPointer(2, gles11::FLOAT, 0, vertices.as_ptr() as *const GLvoid);
        gles.DrawArrays(gles11::TRIANGLES, 0, 6);
    }
}
