use std::collections::HashSet;

use glam::{Vec3, Vec4, uvec4, vec3, vec4};
use indexmap::IndexMap;
use smol_str::format_smolstr;
use tracing::{Level, error, span, warn};
use xc3_model::{
    ImageTexture, IndexMapExt, material::assignments::OutputAssignments, shader_database::Value,
};

use crate::{
    DeviceBufferExt, QueueBufferExt, SharedData,
    monolib::MonolibShaderTextures,
    pipeline::{Output5Type, PipelineKey},
    shader::model::TEXTURE_SAMPLER_COUNT,
    shadergen::ShaderWgsl,
    texture::{default_black_3d_texture, default_black_cube_texture, default_black_texture},
};

#[derive(Debug)]
pub(crate) struct Material {
    pub name: String,

    pub bind_group2: crate::shader::model::bind_groups::BindGroup2,
    pub u_mate_buffer: wgpu::Buffer,

    // The material flags may require a separate pipeline per material.
    // We only store a key here to allow caching.
    pub pipeline_key: PipelineKey,
    // TODO: making this optional is redundant with the prepass bool in the key itself?
    pub prepass_pipeline_key: Option<PipelineKey>,

    pub fur_shell_instance_count: Option<u32>,

    // TODO: is there a way to avoid this field for material animations?
    material: xc3_model::material::Material,
}

impl Material {
    pub fn update_per_material(&self, queue: &wgpu::Queue, models: &xc3_model::Models, frame: f32) {
        queue.write_storage_data(
            &self.u_mate_buffer,
            &[material_u_mate(&self.material, models, frame)],
        );
    }
}

pub(crate) const ALPHA_TEST_TEXTURE: &str = "ALPHA_TEST_TEXTURE";

pub(crate) struct DefaultTextures {
    default_2d: wgpu::TextureView,
    default_3d: wgpu::TextureView,
    default_cube: wgpu::TextureView,
}

impl DefaultTextures {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        // TODO: Is there a better way to handle missing textures?
        let default_2d = default_black_texture(device, queue)
            .create_view(&wgpu::TextureViewDescriptor::default());
        let default_3d =
            default_black_3d_texture(device, queue).create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D3),
                ..Default::default()
            });
        let default_cube =
            default_black_cube_texture(device, queue).create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::Cube),
                ..Default::default()
            });

        Self {
            default_2d,
            default_3d,
            default_cube,
        }
    }
}

#[tracing::instrument(skip_all)]
pub fn create_material(
    device: &wgpu::Device,
    pipelines: &mut HashSet<PipelineKey>,
    material: &xc3_model::material::Material,
    models: &xc3_model::Models,
    textures: &[wgpu::Texture],
    samplers: &[wgpu::Sampler],
    image_textures: &[ImageTexture],
    shared_data: &SharedData,
) -> Material {
    let default_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        min_filter: wgpu::FilterMode::Linear,
        mag_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let default_point_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        min_filter: wgpu::FilterMode::Nearest,
        mag_filter: wgpu::FilterMode::Nearest,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        ..Default::default()
    });

    // Assign material textures by index to make GPU debugging easier.
    // TODO: Match the ordering in the actual in game shader using technique?
    let mut name_to_index: IndexMap<_, _> = (0..material.textures.len())
        .map(|i| (format_smolstr!("s{i}"), i))
        .collect();

    let material_assignments = material.output_assignments(models, image_textures, 0.0);
    let assignments = output_assignments(&material_assignments);

    if material.alpha_test.is_some() {
        name_to_index.entry_index(ALPHA_TEST_TEXTURE.into());
    }

    // TODO: Error if no techniques?
    let technique = material.techniques.last().unwrap();
    let span = span!(
        Level::ERROR,
        "material",
        name = material.name,
        technique = technique.technique_index
    );
    let wgsl = span.in_scope(|| {
        ShaderWgsl::new(
            &material_assignments,
            material.alpha_test.as_ref(),
            material.alpha_texture_channel_index(),
            &mut name_to_index,
        )
    });

    let mut material_textures: [Option<_>; TEXTURE_SAMPLER_COUNT as usize] =
        std::array::from_fn(|_| None);

    for (name, i) in &name_to_index {
        // Alpha textures might not be part of the material.
        if name == ALPHA_TEST_TEXTURE {
            if let Some(alpha) = &material.alpha_test
                && let Some(material_texture) = material_textures.get_mut(*i)
                && let Some(texture) = textures.get(alpha.image_texture_index)
            {
                *material_texture = Some(texture);
            }
        } else if let Some(texture) =
            assign_texture(material, textures, &shared_data.monolib_shader, name)
        {
            if let Some(material_texture) = material_textures.get_mut(*i) {
                *material_texture = Some(texture);
            }
        } else {
            // TODO: find a more elegant way to properly detect errors for G-buffer textures as inputs.
            if !matches!(
                name.as_str(),
                "texCol" | "texEtc" | "texNom" | "texDep" | "texSpecular"
            ) {
                error!("Unable to assign {name} for {:?}", material.name);
            }
        }
    }

    // Use similar calculated parameter values as in game vertex shaders.
    let fur_params = material
        .fur_params
        .as_ref()
        .map(|p| crate::shader::model::FurShellParams {
            xyz_offset: vec3(0.0, p.y_offset * p.shell_width, 0.0),
            instance_count: p.instance_count as f32,
            shell_width: 1.0 / (p.instance_count as f32) * p.shell_width,
            alpha: (1.0 - p.alpha) / p.instance_count as f32,
        })
        .unwrap_or(crate::shader::model::FurShellParams {
            xyz_offset: Vec3::ZERO,
            instance_count: 0.0,
            shell_width: 0.0,
            alpha: 0.0,
        });

    // TODO: What is a good default outline width?
    let outline_width =
        value_channel_assignment(material_assignments.outline_width.as_ref()).unwrap_or(0.005);

    // TODO: Error if no techniques?
    let technique = material.techniques.last().unwrap();

    // Use a storage buffer since wgpu doesn't allow binding arrays and uniform buffers in a bind group.
    let per_material_buffer = device.create_storage_buffer(
        // TODO: include model name?
        &format!(
            "PerMaterial {:?} shd{:04}",
            material.name, technique.technique_index
        ),
        &[crate::shader::model::PerMaterial {
            assignments,
            outline_width,
            fur_params,
            alpha_test_ref: material.alpha_test_ref,
        }],
    );

    let u_mate = material_u_mate(material, models, 0.0);
    let u_mate_buffer = device.create_storage_buffer(
        // TODO: include model name?
        &format!(
            "U_Mate {:?} shd{:04}",
            material.name, technique.technique_index
        ),
        &[u_mate],
    );

    let texture_views = material_textures.map(|t| {
        t.map(|t| {
            t.create_view(&wgpu::TextureViewDescriptor {
                dimension: if t.dimension() == wgpu::TextureDimension::D3 {
                    Some(wgpu::TextureViewDimension::D3)
                } else if t.dimension() == wgpu::TextureDimension::D2
                    && t.depth_or_array_layers() == 6
                {
                    Some(wgpu::TextureViewDimension::Cube)
                } else {
                    Some(wgpu::TextureViewDimension::D2)
                },
                ..Default::default()
            })
        })
    });

    // TODO: better way of handling this?
    let texture_array = texture_view_array(
        &material_textures,
        &texture_views,
        |t| t.dimension() == wgpu::TextureDimension::D2 && t.depth_or_array_layers() == 1,
        &shared_data.default_textures.default_2d,
    );
    let texture_array_3d = texture_view_array(
        &material_textures,
        &texture_views,
        |t| t.dimension() == wgpu::TextureDimension::D3,
        &shared_data.default_textures.default_3d,
    );
    let texture_array_cube = texture_view_array(
        &material_textures,
        &texture_views,
        |t| t.dimension() == wgpu::TextureDimension::D2 && t.depth_or_array_layers() == 6,
        &shared_data.default_textures.default_cube,
    );

    let mut sampler_array = std::array::from_fn(|i| {
        material_sampler(material, samplers, i).unwrap_or(&default_sampler)
    });
    // TODO: how to set samplers for global textures?
    if let Some(i) = name_to_index.get("texDither") {
        // texdither2 is set to clamp to edge.
        sampler_array[*i] = &default_point_sampler;
    }

    // Bind all available textures and samplers.
    // Texture selection happens within generated shader code.
    // Any unused shader code will likely be removed during shader compilation.
    let bind_group2 = crate::shader::model::bind_groups::BindGroup2::from_bindings(
        device,
        crate::shader::model::bind_groups::BindGroupLayout2 {
            textures: &texture_array,
            textures_d3: &texture_array_3d,
            textures_cube: &texture_array_cube,
            samplers: &sampler_array,
            alpha_test_sampler: material
                .alpha_test
                .as_ref()
                .map(|a| a.sampler_index)
                .and_then(|i| samplers.get(i))
                .unwrap_or(&default_sampler),
            per_material: per_material_buffer.as_entire_buffer_binding(),
            u_mate: u_mate_buffer.as_entire_buffer_binding(),
        },
    );

    // Toon and hair materials seem to always use specular.
    // TODO: Is there a more reliable way to check this?
    // TODO: Is any frag shader with 7 outputs using specular?
    // TODO: Something in the wimdo matches up with shader outputs?
    // TODO: unk12-14 in material render flags?
    let output5_type = if material_assignments.mat_id().is_some() {
        if material.render_flags.specular() {
            Output5Type::Specular
        } else {
            // TODO: This case isn't always accurate.
            Output5Type::Emission
        }
    } else {
        // TODO: Set better defaults for xcx models?
        Output5Type::Specular
    };

    // TODO: How to make sure the pipeline outputs match the render pass?
    // Each material only goes in exactly one pass?
    // TODO: Is it redundant to also store the unk type?
    // TODO: Find a more accurate way to detect outline shaders.

    let (pipeline_key, prepass_pipeline_key) = if material.flags.alpha_mask() {
        // Generate both a prepass and regular pipeline if needed.
        // TODO: Is there a better way to store depth prepass pipelines?
        // The depth writes and compare function only happen in the prepass.
        let pipeline_key = PipelineKey {
            technique_index: technique.technique_index,
            technique_type: technique.technique_type,
            flags: xc3_lib::mxmd::StateFlags {
                depth_func: xc3_lib::mxmd::DepthFunc::Equal,
                depth_write_mode: 1,
                ..material.state_flags
            },
            is_outline: material.name.ends_with("_outline"),
            output5_type,
            is_depth_prepass: false,
            is_fur: material.flags.fur(),
            wgsl,
        };
        let prepass_pipeline_key = PipelineKey {
            is_depth_prepass: true,
            flags: material.state_flags,
            ..pipeline_key.clone()
        };
        (pipeline_key, Some(prepass_pipeline_key))
    } else {
        (
            PipelineKey {
                technique_index: technique.technique_index,
                technique_type: technique.technique_type,
                flags: material.state_flags,
                is_outline: material.name.ends_with("_outline"),
                output5_type,
                is_depth_prepass: false,
                is_fur: material.flags.fur(),
                wgsl,
            },
            None,
        )
    };

    // TODO: avoid clone?
    pipelines.insert(pipeline_key.clone());
    if let Some(key) = &prepass_pipeline_key {
        pipelines.insert(key.clone());
    }

    Material {
        name: material.name.clone(),
        bind_group2,
        u_mate_buffer,
        pipeline_key,
        prepass_pipeline_key,
        fur_shell_instance_count: material.fur_params.as_ref().map(|p| p.instance_count),
        material: material.clone(),
    }
}

fn texture_view_array<'a, const N: usize, F: Fn(&wgpu::Texture) -> bool>(
    textures: &[Option<&wgpu::Texture>],
    texture_views: &'a [Option<wgpu::TextureView>],
    check: F,
    default: &'a wgpu::TextureView,
) -> [&'a wgpu::TextureView; N] {
    std::array::from_fn(|i| {
        textures[i]
            .as_ref()
            .and_then(|t| {
                if check(t) {
                    texture_views[i].as_ref()
                } else {
                    None
                }
            })
            .unwrap_or(default)
    })
}

fn output_assignments(
    assignments: &OutputAssignments,
) -> [crate::shader::model::OutputAssignment; 6] {
    [0, 1, 2, 3, 4, 5].map(|i| {
        let assignment = &assignments.output_assignments[i];

        crate::shader::model::OutputAssignment {
            has_channels: uvec4(
                assignment.x.is_some() as u32,
                assignment.y.is_some() as u32,
                assignment.z.is_some() as u32,
                assignment.w.is_some() as u32,
            ),
            default_value: output_default(i),
        }
    })
}

fn value_channel_assignment(assignment: Option<&Value>) -> Option<f32> {
    if let Some(Value::Float(f)) = assignment {
        Some(f.to_float())
    } else {
        None
    }
}

fn create_bit_info(
    mat_id: u32,
    mat_flag: bool,
    hatching_flag: bool,
    specular_col: bool,
    ssr: bool,
) -> f32 {
    // Adapted from xeno3/chr/ch/ch11021013.pcsmt, shd00036, createBitInfo,
    let n_val = mat_id
        | ((ssr as u32) << 3)
        | ((specular_col as u32) << 4)
        | ((mat_flag as u32) << 5)
        | ((hatching_flag as u32) << 6);
    (n_val as f32 + 0.1) / 255.0
}

fn output_default(i: usize) -> Vec4 {
    // TODO: Create a special ID for unrecognized materials instead of toon?
    let etc_flags = create_bit_info(2, false, false, true, false);

    // Choose defaults that have as close to no effect as possible.
    // TODO: Make a struct for this instead?
    // TODO: Move these defaults to xc3_model?
    let output_defaults: [Vec4; 6] = [
        Vec4::ONE,
        Vec4::new(0.0, 0.0, 0.0, etc_flags),
        Vec4::new(0.5, 0.5, 1.0, 0.0),
        Vec4::ZERO,
        Vec4::new(1.0, 1.0, 1.0, 0.0),
        Vec4::ZERO,
    ];

    vec4(
        output_defaults[i][0],
        output_defaults[i][1],
        output_defaults[i][2],
        output_defaults[i][3],
    )
}

fn assign_texture<'a>(
    material: &xc3_model::material::Material,
    textures: &'a [wgpu::Texture],
    monolib_shader: &'a MonolibShaderTextures,
    name: &str,
) -> Option<&'a wgpu::Texture> {
    match material_texture_index(name) {
        Some(texture_index) => {
            // TODO: Why is this sometimes out of range for XC2 maps?

            // Materials are hardcoded to render the last technique.
            // Calculate an index offset to use the second technique's textures.
            let offset = if material.techniques.len() > 1 {
                let potential_offset = material
                    .techniques
                    .first()
                    .map(|t| t.material_texture_count as usize)
                    .unwrap_or_default();
                // TODO: Do xcxde techniques share the texture list?
                if potential_offset >= material.textures.len() {
                    0
                } else {
                    potential_offset
                }
            } else {
                0
            };

            // Search the material textures like "s0" or "s3".
            let image_texture_index = material
                .textures
                .get(texture_index + offset)?
                .image_texture_index;
            textures.get(image_texture_index)
        }
        None => {
            // Search global textures from monolib/shader like "gTResidentTex44".
            monolib_shader.global_texture(name)
        }
    }
}

fn material_texture_index(sampler_name: &str) -> Option<usize> {
    // Convert names like "s3" to index 3.
    // Materials always use this naming convention in the shader.
    // Xenoblade 1 DE uses up to 14 material samplers.
    sampler_name.strip_prefix('s')?.parse().ok()
}

fn material_sampler<'a>(
    material: &xc3_model::material::Material,
    samplers: &'a [wgpu::Sampler],
    index: usize,
) -> Option<&'a wgpu::Sampler> {
    // TODO: Why is this sometimes out of range for XC2 maps?
    material
        .textures
        .get(index)
        .and_then(|texture| samplers.get(texture.sampler_index))
}

fn material_u_mate(
    material: &xc3_model::material::Material,
    models: &xc3_model::Models,
    current_frame: f32,
) -> crate::shader::model::UMate {
    // TODO: should this use reasonable defaults?
    // TODO: log warnings if these can't be assigned?
    // TODO: Some xcxde materials have no work values but still have values set?
    // TODO: these default values aren't always the same?
    let parameters = material.parameters(
        models.material_animations.as_ref(),
        models.unks1_2_3,
        &models.techniques,
        current_frame,
    );
    crate::shader::model::UMate {
        g_al_inf: [parameters.alpha_info.into()],
        g_dp_rat: array_parameter(&parameters.dp_rat, Vec4::ZERO),
        g_d_t_wrk: array_parameter(&parameters.dt_work, Vec4::ZERO),
        g_mat_amb: array_parameter(&parameters.material_ambient, vec4(0.231, 0.26895, 0.3, 1.0)),
        g_mat_col: [material.color.into()],
        g_mat_spec: array_parameter(&parameters.material_specular, vec4(0.0, 0.0, 0.0, 0.02)),
        g_mdl_parm: array_parameter(&parameters.model_param, Vec4::ZERO),
        g_pj_mat: [Vec4::ZERO; 3],
        g_proj_tex_mat: array_parameter(&parameters.projection_tex_matrix, Vec4::ZERO),
        g_tex_mat: array_parameter(&parameters.tex_matrix, Vec4::ZERO),
        g_toon_head_mat: [Vec4::ZERO; 3],
        g_wrk_col: array_parameter(&parameters.work_color, Vec4::ZERO),
        g_wrk_fl4: array_parameter(&parameters.work_float4, Vec4::ZERO),
        g_aa_map: array_parameter(&parameters.aa_map, Vec4::ZERO),
    }
}

fn array_parameter<const N: usize>(parameter: &Option<Vec<[f32; 4]>>, default: Vec4) -> [Vec4; N] {
    parameter
        .as_ref()
        .map(|m| {
            // The WGSL shader defines the max required length for all shaders.
            // Fill in as many values as possible since not all will be used.
            let mut array = [Vec4::ZERO; N];
            for (v, m_v) in array.iter_mut().zip(m) {
                *v = (*m_v).into();
            }
            array
        })
        .unwrap_or([default; N])
}
