//! Warhammer III's frame, drawn with its own shaders behind the same [`crate::renderer::Renderer`] as the other games' (docs/re/warhammer_3_sky.md):
//! the campaign's sky, then the pass that maps it to the screen. Nothing else of the scene is drawn yet.
//!
//! Its shaders are found by their source, entry point and defines (`fxc/<source>_<hash>.hlsl_compiled`), and a model says which it takes:
//! `.wsmodel` (geometry and materials) > `.xml.material` (textures and parameters) > `.xml.shader` (source, entry points, states).

use std::collections::{BTreeMap, HashSet};
use std::io::Cursor;
use std::rc::Rc;
use std::sync::Arc;

use rpfm_lib::files::Decodeable;
use rpfm_lib::files::bmd::Bmd;
use rpfm_lib::files::bmd::common::Matrix;
use rpfm_lib::files::hlsl_compiled::HlslCompiled;
use wce_d3d11::*;
use wce_formats::rigid_model;
use wce_formats::xml_doc::{XmlDoc, decode_entities};
use wce_foundation::log;
use wce_foundation::math::{Float3, look_at_lh, perspective_lh};
use wce_scene::camera::Camera;
use wce_scene::environment::{EnvironmentParams, Warhammer3Environment};
use wce_vfs::files::Files;

use crate::RenderError;
use crate::cbuffers::ConstantBuffers;
use crate::render_target::RenderTarget;
use crate::shader_lib::{GameShader, ShaderLibrary, bind_sampler, bind_shader, bind_srv};
use crate::texture::{Texture, load_dds, load_dds_array};

const TO_SCREEN: &str = "fx/hdr_to_screen.hlsl";

/// The only material shader drawn: the campaign's skies all take it.
const BASIC_SKY: &str = "shaders/basic_sky.xml.hlsl";

/// A vertex of a rigid model as `vs40_main` takes it: position, two uvs, normal, tangent, bitangent, colour.
const VERTEX: usize = 6 * 4;

/// An instance: the world matrix's three rows and six vectors of parameters the sky's pixel shader doesn't read.
const INSTANCE: usize = 9 * 4;

fn failed<E: std::fmt::Display>(what: &str) -> impl FnOnce(E) -> RenderError + '_ {
    move |error| RenderError(format!("{what}: {error}"))
}

/// A path as the packs name it.
fn pack_path(path: &str) -> String {
    path.trim().replace('\\', "/").to_lowercase()
}

/// The text of an element without children.
fn text(doc: &XmlDoc, element: usize) -> String {
    let start = doc.elements()[element].start_end;
    let rest = &doc.original_text()[start..doc.elements()[element].end_off];
    let end = rest.iter().position(|&b| b == b'<').unwrap_or(rest.len());
    String::from_utf8_lossy(&decode_entities(&rest[..end])).trim().to_owned()
}

/// The text of an element's first child of a name.
fn child_text(doc: &XmlDoc, element: usize, name: &str) -> Option<String> {
    doc.elements()[element].children.iter().find(|&&c| doc.elements()[c].name == name).map(|&c| text(doc, c))
}

/// The text of the document's first element of a name.
fn first_text(doc: &XmlDoc, name: &str) -> Option<String> {
    doc.elements_named(name).first().map(|&e| text(doc, e))
}

/// What a `.wsmodel` says: its geometry, and the material of each mesh of its first level of detail.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelFile {
    pub geometry: String,
    pub materials: BTreeMap<usize, String>,
}

impl ModelFile {
    /// Reads a `.wsmodel`; `None` without a geometry. One without a version lists its materials in the meshes' order, without their indices.
    pub fn read(doc: &XmlDoc) -> Option<Self> {
        let geometry = pack_path(&first_text(doc, "geometry")?);
        let index = |element: usize, name: &str| doc.get(element, name).and_then(|v| v.parse::<usize>().ok());
        let first_lod = doc.elements_named("material").iter().copied().filter(|&e| index(e, "lod_index").is_none_or(|lod| lod == 0));
        let materials = first_lod.enumerate().map(|(i, e)| (index(e, "part_index").unwrap_or(i), pack_path(&text(doc, e)))).collect();
        Some(Self { geometry, materials })
    }
}

/// What a `.xml.material` says: its `.xml.shader`, its textures by the shader's names, and its parameters' numbers in the file's order,
/// which is their order in the shader's `xml_auto_array_parameters` (checked on `basic_sky`: the disassembly's offsets).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialFile {
    pub shader: String,
    pub textures: BTreeMap<String, String>,
    pub parameters: Vec<f32>,
}

impl MaterialFile {
    /// Reads a `.xml.material`; `None` without a shader.
    pub fn read(doc: &XmlDoc) -> Option<Self> {
        let shader = pack_path(&first_text(doc, "shader")?);
        let textures = doc.elements_named("texture").iter();
        let textures = textures.filter_map(|&e| Some((child_text(doc, e, "slot")?, pack_path(&child_text(doc, e, "source")?)))).collect();
        let values = doc.elements_named("param").iter().filter_map(|&e| child_text(doc, e, "value"));
        let parameters = values.flat_map(|v| v.split(',').map(|n| n.trim().parse().unwrap_or_default()).collect::<Vec<f32>>()).collect();
        Some(Self { shader, textures, parameters })
    }
}

/// The bytecode of a shader by its source and entry point, among the files named by that source: the one compiled without any define but
/// its shader model and stage. `None` when there is none.
fn find_shader(files: &dyn Files, source: &str, entry: &str) -> Option<Vec<u8>> {
    let stem = format!("fxc/{}_", source.replace(['/', '.'], "_"));
    files.list(&stem, ".hlsl_compiled").iter().find_map(|path| {
        let bytes = files.read(path).ok()?;
        let file = HlslCompiled::decode(&mut Cursor::new(&bytes), &None).ok()?;
        let plain = file.defines().iter().all(|d| d.name().starts_with("SM_") || d.name().ends_with("_SHADER"));
        let found = plain && pack_path(file.source()) == source && file.shader_name() == entry;
        found.then(|| file.shaders().first().cloned()).flatten()
    })
}

/// A mesh of the sky with what draws it.
#[derive(Debug)]
struct SkyMesh {
    vertices: ID3D11Buffer,
    indices: ID3D11Buffer,
    index_count: u32,
    instance: ID3D11Buffer,
    parameters: ID3D11ShaderResourceView,

    /// The material's own sky texture.
    base: Option<Texture>,
    vs: Rc<GameShader>,
    ps: Rc<GameShader>,
}

/// What an environment's files make: kept until another environment names others.
#[derive(Debug, Default)]
struct Sky {
    prefab: String,
    texture_path: String,
    lut_path: String,
    meshes: Vec<SkyMesh>,

    /// The environment's texture, as the one slice of `t_skydome_texture_array`.
    texture: Option<Texture>,
    lut: Option<Texture>,
}

/// The scene's colours before the screen pass, at the view's size.
#[derive(Debug)]
struct Hdr {
    size: (u32, u32),
    rtv: ID3D11RenderTargetView,
    srv: ID3D11ShaderResourceView,
}

/// Warhammer III's passes and what they keep between frames.
pub struct Warhammer3 {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    files: Arc<dyn Files>,
    lib: ShaderLibrary,
    cbs: ConstantBuffers,
    sky: Sky,
    hdr: Option<Hdr>,
    wrap: ID3D11SamplerState,
    clamp: ID3D11SamplerState,
    rasterizer: ID3D11RasterizerState,
    screen_triangle: ID3D11Buffer,

    /// The shaders the game doesn't have, by source and entry point: looking for one decodes every file of its source.
    missing: HashSet<String>,

    /// What couldn't be loaded or drawn, newest first, each said once: a missing file fails every frame.
    failures: Vec<String>,
}

impl std::fmt::Debug for Warhammer3 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Warhammer3").field("sky", &self.sky.prefab).finish_non_exhaustive()
    }
}

/// A buffer that never changes.
fn buffer(dev: &ID3D11Device, data: &[u8], bind: D3D11_BIND_FLAG) -> Result<ID3D11Buffer, RenderError> {
    let desc = D3D11_BUFFER_DESC { ByteWidth: data.len() as u32, BindFlags: bind as u32, ..Default::default() };
    Ok(dev.create_buffer(&desc, Some(data))?)
}

/// A structured buffer of one element.
fn structured(dev: &ID3D11Device, data: &[f32]) -> Result<ID3D11ShaderResourceView, RenderError> {
    let size = size_of_val(data) as u32;
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: size,
        BindFlags: D3D11_BIND_SHADER_RESOURCE as u32,
        MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED as u32,
        StructureByteStride: size,
        ..Default::default()
    };
    let buffer = dev.create_buffer(&desc, Some(bytemuck::cast_slice(data)))?;
    Ok(dev.create_shader_resource_view(&buffer, None)?)
}

impl Warhammer3 {
    /// # Errors
    ///
    /// Fails if the device refuses a state.
    pub fn new(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, files: Arc<dyn Files>) -> Result<Self, RenderError> {
        let sampler = |address| {
            dev.create_sampler_state(&D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: address,
                AddressV: address,
                AddressW: address,
                MaxLOD: D3D11_FLOAT32_MAX,
                ..Default::default()
            })
        };

        // basic_sky.xml.shader's rasterizer state: counter-clockwise faces culled, no depth clip.
        let rasterizer = D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_BACK, ..Default::default() };
        // hdr_to_screen's vertex: position, uv, colour. One triangle over the whole view.
        let triangle =
            [[-1.0f32, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], [3.0, 1.0, 0.0, 2.0, 0.0, 0.0, 0.0], [-1.0, -3.0, 0.0, 0.0, 2.0, 0.0, 0.0]];
        Ok(Self {
            wrap: sampler(D3D11_TEXTURE_ADDRESS_WRAP)?,
            clamp: sampler(D3D11_TEXTURE_ADDRESS_CLAMP)?,
            rasterizer: dev.create_rasterizer_state(&rasterizer)?,
            screen_triangle: buffer(dev, bytemuck::cast_slice(&triangle), D3D11_BIND_VERTEX_BUFFER)?,
            lib: ShaderLibrary::new(dev),
            dev: dev.clone(),
            ctx: ctx.clone(),
            files,
            cbs: ConstantBuffers::default(),
            sky: Sky::default(),
            hdr: None,
            missing: HashSet::new(),
            failures: vec![],
        })
    }

    /// What couldn't be loaded or drawn, newest first.
    pub fn failures(&self) -> &[String] {
        &self.failures
    }

    fn shader(&mut self, source: &str, entry: &str) -> Result<Rc<GameShader>, RenderError> {
        let (files, name) = (&self.files, format!("{source} {entry}"));
        let none = || RenderError(format!("{source}: no shader {entry}"));
        if self.missing.contains(&name) {
            return Err(none());
        }

        let missing = &mut self.missing;
        self.lib.own(&mut self.cbs, &name, || {
            find_shader(files.as_ref(), source, entry).ok_or_else(|| {
                missing.insert(name.clone());
                none()
            })
        })
    }

    fn xml(&self, path: &str) -> Result<XmlDoc, RenderError> {
        XmlDoc::parse(self.files.read(path).map_err(failed(path))?).map_err(failed(path))
    }

    fn texture(&self, path: &str) -> Result<Texture, RenderError> {
        load_dds(&self.dev, &self.files.read(path).map_err(failed(path))?, false).map_err(failed(path))
    }

    /// The meshes of a sky prefab's props.
    fn load_prefab(&mut self, path: &str) -> Result<Vec<SkyMesh>, RenderError> {
        let bmd = Bmd::decode(&mut Cursor::new(self.files.read(path).map_err(failed(path))?), &None).map_err(failed(path))?;
        let mut meshes = vec![];
        for prop in bmd.prop_list().props() {
            let Some(model) = bmd.prop_list().keys().get(*prop.key_index() as usize).map(|key| pack_path(key)) else { continue };
            let t = prop.transform();
            let world = [[t.m00(), t.m10(), t.m20(), t.m30()], [t.m01(), t.m11(), t.m21(), t.m31()], [t.m02(), t.m12(), t.m22(), t.m32()]];
            let before = meshes.len();
            if let Err(e) = self.load_model(&model, &world, &mut meshes) {
                let drawn = meshes.len() - before;
                self.say::<()>(&RenderError(format!("{}; {model} is drawn with {drawn} of its parts", e.0)));
            }
        }

        Ok(meshes)
    }

    /// The meshes of a `.wsmodel` drawn with a world matrix (its three rows, for column vectors).
    fn load_model(&mut self, path: &str, world: &[[f32; 4]; 3], meshes: &mut Vec<SkyMesh>) -> Result<(), RenderError> {
        let model = ModelFile::read(&self.xml(path)?).ok_or_else(|| RenderError(format!("{path}: no geometry")))?;
        let bytes = self.files.read(&model.geometry).map_err(failed(&model.geometry))?;
        let rigid = rigid_model::decode(&bytes).map_err(failed(&model.geometry))?;
        let mut instance = [1.0f32; INSTANCE];
        instance[..12].copy_from_slice(world.as_flattened());
        let instance = buffer(&self.dev, bytemuck::cast_slice(&instance), D3D11_BIND_VERTEX_BUFFER)?;
        for (part, block) in rigid.lods().first().map_or(&[][..], |lod| lod.mesh_blocks()).iter().enumerate() {
            let Some(path) = model.materials.get(&part) else { continue };
            let material = MaterialFile::read(&self.xml(path)?).ok_or_else(|| RenderError(format!("{path}: no shader")))?;
            let technique = self.xml(&material.shader)?;
            let named = |name: &str| first_text(&technique, name).ok_or_else(|| RenderError(format!("{}: no {name}", material.shader)));
            let source = pack_path(&named("source")?);
            if source != BASIC_SKY {
                return Err(RenderError(format!("{path}: its shader {source} is not drawn yet")));
            }

            let (vs, ps) = (self.shader(&source, &named("vs")?)?, self.shader(&source, &named("ps")?)?);
            let mesh = block.mesh();
            let mut vertices = Vec::with_capacity(mesh.vertices().len() * VERTEX);
            for v in mesh.vertices() {
                let (p, uv, uv2, c) = (v.position(), v.texture_coordinate(), v.texture_coordinate2(), v.uk_1());
                vertices.extend([p.x, p.y, p.z, p.w, uv.x, uv.y, uv2.x, uv2.y]);
                for n in [v.normal(), v.tangent(), v.bitangent()] {
                    // As the file's bytes, 0 to 1.
                    vertices.extend([n.x, n.y, n.z, n.w].map(|x| x * 0.5 + 0.5));
                }

                vertices.extend([c.x, c.y, c.z, c.w].map(|b| f32::from(b) / 255.0));
            }

            let base = material.textures.get("t_xml_base_colour").map(|path| self.texture(path)).transpose()?;
            meshes.push(SkyMesh {
                vertices: buffer(&self.dev, bytemuck::cast_slice(&vertices), D3D11_BIND_VERTEX_BUFFER)?,
                indices: buffer(&self.dev, bytemuck::cast_slice(mesh.indices()), D3D11_BIND_INDEX_BUFFER)?,
                index_count: mesh.indices().len() as u32,
                instance: instance.clone(),
                parameters: structured(&self.dev, &material.parameters)?,
                base,
                vs,
                ps,
            });
        }

        Ok(())
    }

    /// Loads what the environment names and the last one didn't. What is missing is said once and not drawn.
    fn load(&mut self, env: &Warhammer3Environment) {
        let prefab = pack_path(&env.prefab);
        if self.sky.prefab != prefab {
            self.sky.meshes = if prefab.is_empty() { vec![] } else { self.load_prefab(&prefab).unwrap_or_else(|e| self.say(&e)) };
            self.sky.prefab = prefab;
        }

        let texture = pack_path(&env.sky_texture);
        if self.sky.texture_path != texture {
            self.sky.texture = (!texture.is_empty()).then(|| match self.files.read(&texture) {
                Ok(bytes) => load_dds_array(&self.dev, &[Some(&bytes)], false, false).0,
                Err(e) => {
                    self.say::<()>(&RenderError(e));
                    Texture::default()
                }
            });
            self.sky.texture_path = texture;
        }

        let lut = if env.lut.is_empty() { "lut/default.dds".to_owned() } else { format!("lut/{}.dds", pack_path(&env.lut)) };
        if self.sky.lut_path != lut {
            self.sky.lut = match self.texture(&lut) {
                Ok(texture) => Some(texture),
                Err(e) => {
                    self.say::<()>(&e);
                    None
                }
            };
            self.sky.lut_path = lut;
        }
    }

    fn say<T: Default>(&mut self, error: &RenderError) -> T {
        if !self.failures.contains(&error.0) {
            log::warn(&error.0);
            self.failures.insert(0, error.0.clone());
        }

        T::default()
    }

    /// Draws a frame into a target.
    pub fn render(&mut self, env: &EnvironmentParams, camera: &Camera, time_s: f32, target: &RenderTarget) {
        let Some(own) = env.warhammer_3.as_ref() else {
            if let Some(rtv) = target.rtv() {
                self.ctx.clear_render_target_view(rtv, [0.0, 0.0, 0.0, 1.0]);
            }

            return;
        };

        self.load(own);
        if let Err(e) = self.draw(env, own, camera, time_s, target) {
            self.say::<()>(&e);
        }
    }

    fn draw(
        &mut self,
        env: &EnvironmentParams,
        own: &Warhammer3Environment,
        camera: &Camera,
        time_s: f32,
        target: &RenderTarget,
    ) -> Result<(), RenderError> {
        let (w, h) = (target.width(), target.height());
        let Some(screen) = target.rtv().cloned() else { return Ok(()) };
        let (screen_vs, screen_ps) = (self.shader(TO_SCREEN, "vs40_main")?, self.shader(TO_SCREEN, "ps40_main_sm40")?);
        let hdr = self.hdr_target(w, h)?;
        self.set_constants(env, own, camera, time_s, (w as f32, h as f32));
        self.cbs.upload(&self.dev, &self.ctx)?;

        let ctx = &self.ctx;
        ctx.set_viewports(&[D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1.0, ..Default::default() }]);
        ctx.set_render_targets(&[Some(hdr.0.clone())], None);
        ctx.clear_render_target_view(&hdr.0, [0.0, 0.0, 0.0, 1.0]);
        ctx.set_blend_state(None);
        ctx.set_depth_stencil_state(None, 0);
        ctx.set_rasterizer_state(Some(&self.rasterizer));
        ctx.set_topology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
        for m in &self.sky.meshes {
            let element = |name, index, offset: u32, instanced| {
                InputElement::new(name, index, DXGI_FORMAT_R32G32B32A32_FLOAT, u32::from(instanced), offset * 16, instanced)
            };
            let mut layout = vec![element(c"POSITION", 0, 0, false), element(c"TEXCOORD", 0, 1, false)];
            layout.extend((0..3).map(|i| element(c"NORMAL", i, 2 + i, false)));
            layout.push(element(c"COLOR", 0, 5, false));
            layout.extend((0..9).map(|i| element(c"POSITION", 1 + i, i, true)));
            ctx.set_input_layout(Some(&self.lib.layout(&m.vs, "rigid", &layout)?));
            let strides = [VERTEX, INSTANCE].map(|n| (n * size_of::<f32>()) as u32);
            ctx.set_vertex_buffers(0, &[Some(m.vertices.clone()), Some(m.instance.clone())], &strides, &[0, 0]);
            ctx.set_index_buffer(Some(&m.indices), DXGI_FORMAT_R16_UINT, 0);
            bind_shader(ctx, &m.vs, &self.cbs);
            bind_shader(ctx, &m.ps, &self.cbs);
            bind_srv(ctx, &m.ps, "t_skydome_texture_array", self.sky.texture.as_ref().and_then(|t| t.srv.as_ref()));
            bind_srv(ctx, &m.ps, "t_xml_base_colour", m.base.as_ref().and_then(|t| t.srv.as_ref()));
            bind_srv(ctx, &m.ps, "xml_auto_array_parameters", Some(&m.parameters));
            for name in m.ps.samplers.keys() {
                bind_sampler(ctx, &m.ps, name, Some(&self.wrap));
            }

            ctx.draw_indexed_instanced(m.index_count, 1, 0, 0, 0);
        }

        let layout = [
            InputElement::new(c"POSITION", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 0, false),
            InputElement::new(c"TEXCOORD", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 12, false),
            InputElement::new(c"COLOR", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 20, false),
        ];
        ctx.set_render_targets(&[Some(screen)], None);
        ctx.set_input_layout(Some(&self.lib.layout(&screen_vs, "screen", &layout)?));
        ctx.set_vertex_buffers(0, &[Some(self.screen_triangle.clone())], &[28], &[0]);
        bind_shader(ctx, &screen_vs, &self.cbs);
        bind_shader(ctx, &screen_ps, &self.cbs);
        bind_srv(ctx, &screen_ps, "g_hdr_rgb_texture", Some(&hdr.1));
        bind_srv(ctx, &screen_ps, "lut_texture_1", self.sky.lut.as_ref().and_then(|t| t.srv.as_ref()));
        for name in screen_ps.samplers.keys() {
            bind_sampler(ctx, &screen_ps, name, Some(&self.clamp));
        }

        ctx.draw(3, 0);

        // The next frame draws into it.
        bind_srv(ctx, &screen_ps, "g_hdr_rgb_texture", None);
        Ok(())
    }

    fn hdr_target(&mut self, w: u32, h: u32) -> Result<(ID3D11RenderTargetView, ID3D11ShaderResourceView), RenderError> {
        if self.hdr.as_ref().is_none_or(|hdr| hdr.size != (w, h)) {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE) as u32,
                ..Default::default()
            };
            let texture = self.dev.create_texture_2d(&desc, None)?;
            let (rtv, srv) = (self.dev.create_render_target_view(&texture, None)?, self.dev.create_shader_resource_view(&texture, None)?);
            self.hdr = Some(Hdr { size: (w, h), rtv, srv });
        }

        self.hdr.as_ref().map(|hdr| (hdr.rtv.clone(), hdr.srv.clone())).ok_or_else(|| RenderError("no scene target".to_owned()))
    }

    fn set_constants(&mut self, env: &EnvironmentParams, own: &Warhammer3Environment, camera: &Camera, time_s: f32, (w, h): (f32, f32)) {
        let cbs = &mut self.cbs;
        // The vertex shader places a model relative to the camera: the sky is around it wherever it is.
        let view = look_at_lh(Float3::default(), camera.target - camera.eye, camera.up);
        let view_projection = perspective_lh(camera.fov_y, w / h, camera.znear, camera.zfar) * view;
        cbs.set_m("camera", "view_projection", view_projection.data());
        cbs.set_f("camera", "camera_position", &[0.0; 3]);
        cbs.set_f("camera", "time_in_sec", &[time_s]);
        cbs.set_f("camera", "g_screen_size", &[w, h, 1.0 / w, 1.0 / h]);
        let sun = env.to_sun();
        cbs.set_f("lighting_VS_PS", "sun_direction", &[sun.x, sun.y, sun.z]);
        // ASSUMPTION: the direction's convention. Only skies that flow (`flow_power`) show it.
        let wind = own.wind_dir_degrees.to_radians();
        cbs.set_f("cb_environment", "g_wind_direction", &[wind.sin(), wind.cos()]);
        // ASSUMPTION: the lighting's sun_colour_scale, by the name, and not its sky_colour_scale: files with a sky have that one at 0
        // (combi/default.environment), and the shader multiplies the sky by this.
        cbs.set_f("cb_environment", "g_cubemap_sun_colour_scale", &[own.sun_colour_scale]);

        // The environment's texture alone. The campaign's weathers crossfade up to eight.
        cbs.set_i("environment_PS", "g_skydome_texture_array_enabled", i32::from(!own.sky_texture.is_empty()));
        cbs.set_i("environment_PS", "g_skydome_texture_count", 1);
        cbs.set_i("environment_PS", "g_skydome_texture_indices", 0);
        cbs.set_f("environment_PS", "g_skydome_texture_weights", &[1.0]);

        cbs.set_f("tone_mapping", "g_tone_mapping_brightness", &[own.brightness]);
        cbs.set_f("tone_mapping", "g_tone_mapping_burn", &[own.burn]);
        cbs.set_f("colorimetry_VS_PS", "g_brightness", &[env.output_brightness]);
        cbs.set_f("colorimetry_VS_PS", "g_inv_gamma_output", &[1.0 / env.output_gamma.max(0.1)]);
        cbs.set_m("hdr_to_screen_PS", "colour_matrix", wce_foundation::math::Float4x4::IDENTITY.data());
        // The first of the three tables; the others are the campaign's other weathers.
        cbs.set_f("hdr_to_screen_PS", "lut_weights", &[1.0]);
        cbs.set_f("hdr_to_screen_PS", "overscan", &[1.0]);
    }
}
