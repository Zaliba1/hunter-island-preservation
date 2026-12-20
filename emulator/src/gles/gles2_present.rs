/* SPDX-License-Identifier: MPL-2.0 */
//! GLES3-only presenter. No GLES1 matrix/client-array entry points are used.
use super::{shader_raw as gl,GLES};
use crate::matrix::Matrix;
use std::ffi::CString;

// GLES3 presentation always uses a dedicated VAO. No guest attribute array
// or client pointer needs to be inspected, rewritten or re-uploaded per frame.
const CAPS: [u32; 9] = [gl::BLEND, gl::CULL_FACE, gl::DEPTH_TEST, gl::SCISSOR_TEST,
    gl::STENCIL_TEST, gl::POLYGON_OFFSET_FILL, gl::SAMPLE_ALPHA_TO_COVERAGE,
    gl::SAMPLE_COVERAGE, gl::RASTERIZER_DISCARD];

unsafe fn int(name:u32) -> u32 {
    let mut n = 0;
    gl::GetIntegerv(name, &mut n);
    n as u32
}

struct GuestState {
    program: u32,
    vao: u32,
    array_buffer: u32,
    read_fbo: u32,
    draw_fbo: u32,
    active: u32,
    texture: u32,
    viewport: [i32; 4],
    clear: [f32; 4],
    mask: [u8; 4],
    caps: [u8; 9],
}
impl GuestState {
    unsafe fn save() -> Self {
        let active = int(gl::ACTIVE_TEXTURE);
        gl::ActiveTexture(gl::TEXTURE0);
        let mut viewport = [0; 4];
        let mut clear = [0.; 4];
        let mut mask = [0; 4];
        gl::GetIntegerv(gl::VIEWPORT,viewport.as_mut_ptr());
        gl::GetFloatv(gl::COLOR_CLEAR_VALUE,clear.as_mut_ptr());
        gl::GetBooleanv(gl::COLOR_WRITEMASK,mask.as_mut_ptr());
        Self {
            active, viewport, clear, mask, caps: CAPS.map(|cap| gl::IsEnabled(cap)),
            program: int(gl::CURRENT_PROGRAM), vao: int(gl::VERTEX_ARRAY_BINDING),
            array_buffer: int(gl::ARRAY_BUFFER_BINDING), texture: int(gl::TEXTURE_BINDING_2D),
            read_fbo: int(gl::READ_FRAMEBUFFER_BINDING), draw_fbo: int(gl::DRAW_FRAMEBUFFER_BINDING),
        }
    }
}

impl Drop for GuestState {
    fn drop(&mut self) {
        // SAFETY: the guard lives entirely inside draw() on the current context.
        unsafe {
            gl::BindVertexArray(self.vao);
            gl::BindBuffer(gl::ARRAY_BUFFER, self.array_buffer);
            gl::UseProgram(self.program);
            gl::ActiveTexture(gl::TEXTURE0);
            gl::BindTexture(gl::TEXTURE_2D, self.texture);
            gl::ActiveTexture(self.active);
            gl::BindFramebuffer(gl::READ_FRAMEBUFFER, self.read_fbo);
            gl::BindFramebuffer(gl::DRAW_FRAMEBUFFER, self.draw_fbo);
            let [x,y,w,h] = self.viewport;
            gl::Viewport(x,y,w,h);
            let [r,g,b,a] = self.clear;
            gl::ClearColor(r,g,b,a);
            let [r,g,b,a] = self.mask;
            gl::ColorMask(r,g,b,a);
            for (cap,on) in CAPS.into_iter().zip(self.caps) {
                if on != 0 { gl::Enable(cap) } else { gl::Disable(cap) }
            }
        }
    }
}

// Owned by exactly one GLES2NativeContext and released by context teardown.
pub struct Presenter {
    filters: super::fsr::FsrPresenter,
    program: u32,
    vao: u32,
    vbo: u32,
    texture: u32,
    fbo: u32,
    attached: Option<u32>,
    initialized: bool,
    nearest: Option<bool>,
    size: (i32,i32),
    rotation: i32,
}
unsafe fn shader(kind:u32,source:&str)->u32 {
    let shader=gl::CreateShader(kind);let text=CString::new(source).unwrap();
    gl::ShaderSource(shader,1,&text.as_ptr(),std::ptr::null());gl::CompileShader(shader);
    let mut ok=0;gl::GetShaderiv(shader,gl::COMPILE_STATUS,&mut ok);
    if ok==0 {let mut log=vec![0u8;4096];let mut n=0;gl::GetShaderInfoLog(shader,4096,&mut n,log.as_mut_ptr().cast());panic!("Android presenter shader: {}",String::from_utf8_lossy(&log[..n.max(0) as usize]));}
    shader
}
impl Presenter {
    pub unsafe fn new()->Self {
        let vertex=shader(gl::VERTEX_SHADER,"#version 100\nattribute vec2 position; attribute vec2 texcoord; uniform mat2 rotation; varying vec2 uv; void main(){gl_Position=vec4(position,0.,1.); uv=rotation*(texcoord-vec2(.5))+vec2(.5);}");
        let fragment=shader(gl::FRAGMENT_SHADER,"#version 100\nprecision mediump float; uniform sampler2D image; varying vec2 uv; void main(){gl_FragColor=texture2D(image,uv);}");
        let program=gl::CreateProgram();gl::AttachShader(program,vertex);gl::AttachShader(program,fragment);
        gl::BindAttribLocation(program,0,c"position".as_ptr());gl::BindAttribLocation(program,1,c"texcoord".as_ptr());gl::LinkProgram(program);
        let mut ok=0;gl::GetProgramiv(program,gl::LINK_STATUS,&mut ok);assert_ne!(ok,0,"Android presenter program link failed");
        gl::DeleteShader(vertex);gl::DeleteShader(fragment);
        let mut vao=0;let mut vbo=0;let mut texture=0;gl::GenVertexArrays(1,&mut vao);gl::GenBuffers(1,&mut vbo);gl::GenTextures(1,&mut texture);
        let mut fbo=0;
        gl::GenFramebuffers(1, &mut fbo);
        Self { filters: Default::default(), program, vao, vbo, texture, fbo, attached: None,
            initialized: false, nearest: None, size: (0,0), rotation: gl::GetUniformLocation(program,c"rotation".as_ptr()) }
    }

    pub fn invalidate_attachment(&mut self) {
        // Deleting a name or replacing storage can invalidate a cached check.
        self.attached = None;
    }

    pub unsafe fn draw(&mut self,context:&mut dyn GLES,viewport:(u32,u32,u32,u32),rotation:Matrix<2>,nearest:bool,upscale:super::present::UpscaleMode) -> bool {
        let renderbuffer = int(gl::RENDERBUFFER_BINDING);
        if renderbuffer == 0 { return false; }
        let mut width=0;
        let mut height=0;
        gl::GetRenderbufferParameteriv(gl::RENDERBUFFER, gl::RENDERBUFFER_WIDTH, &mut width);
        gl::GetRenderbufferParameteriv(gl::RENDERBUFFER, gl::RENDERBUFFER_HEIGHT, &mut height);
        if width <= 0 || height <= 0 || (width as u64)*(height as u64) > 16*1024*1024 { return false; }

        let _restore = GuestState::save();
        gl::BindFramebuffer(gl::FRAMEBUFFER, self.fbo);
        if self.attached != Some(renderbuffer) || self.size != (width,height) {
            gl::FramebufferRenderbuffer(gl::FRAMEBUFFER,gl::COLOR_ATTACHMENT0,gl::RENDERBUFFER,renderbuffer);
            if gl::CheckFramebufferStatus(gl::FRAMEBUFFER) != gl::FRAMEBUFFER_COMPLETE {
                self.invalidate_attachment();
                return false;
            }
            self.attached = Some(renderbuffer);
        }
        for cap in CAPS { gl::Disable(cap) }
        gl::UseProgram(self.program);
        gl::BindVertexArray(self.vao);
        gl::BindTexture(gl::TEXTURE_2D, self.texture);
        if !self.initialized {
            gl::Uniform1i(gl::GetUniformLocation(self.program,c"image".as_ptr()), 0);
            gl::TexParameteri(gl::TEXTURE_2D,gl::TEXTURE_WRAP_S,gl::CLAMP_TO_EDGE as i32);
            gl::TexParameteri(gl::TEXTURE_2D,gl::TEXTURE_WRAP_T,gl::CLAMP_TO_EDGE as i32);
            let vertices:[f32;16]=[-1.,-1.,0.,0., 1.,-1.,1.,0., -1.,1.,0.,1., 1.,1.,1.,1.];
            gl::BindBuffer(gl::ARRAY_BUFFER, self.vbo);
            gl::BufferData(gl::ARRAY_BUFFER,std::mem::size_of_val(&vertices) as isize,vertices.as_ptr().cast(),gl::STATIC_DRAW);
            gl::EnableVertexAttribArray(0);
            gl::EnableVertexAttribArray(1);
            gl::VertexAttribPointer(0,2,gl::FLOAT,gl::FALSE,16,std::ptr::null());
            gl::VertexAttribPointer(1,2,gl::FLOAT,gl::FALSE,16,8usize as *const _);
            self.initialized = true;
        }
        if self.size != (width,height) {
            gl::CopyTexImage2D(gl::TEXTURE_2D,0,gl::RGBA,0,0,width,height,0);
            self.size = (width,height);
        } else {
            gl::CopyTexSubImage2D(gl::TEXTURE_2D,0,0,0,0,0,width,height);
        }
        if self.nearest != Some(nearest) {
            super::present::set_presentation_filter(context, nearest);
            self.nearest = Some(nearest);
        }
        gl::BindFramebuffer(gl::FRAMEBUFFER,0);
        gl::ColorMask(gl::TRUE,gl::TRUE,gl::TRUE,gl::TRUE);
        gl::ClearColor(0.,0.,0.,1.);
        gl::Clear(gl::COLOR_BUFFER_BIT);
        gl::Viewport(viewport.0 as i32,viewport.1 as i32,viewport.2 as i32,viewport.3 as i32);
        gl::UniformMatrix2fv(self.rotation,1,gl::FALSE,rotation.columns().as_ptr().cast());
        let src = (width as u32,height as u32);
        if !super::present::filter_allowed(upscale,nearest,src,viewport,rotation)
            || self.filters.draw(upscale,src,viewport,rotation).is_none() {
            gl::DrawArrays(gl::TRIANGLE_STRIP,0,4);
        }
        true
    }
}
