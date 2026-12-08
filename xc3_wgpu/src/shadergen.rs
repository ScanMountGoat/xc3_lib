use std::{collections::BTreeSet, fmt::Write, sync::LazyLock};

use aho_corasick::AhoCorasick;
use case::CaseExt;
use indexmap::IndexMap;
use indoc::formatdoc;
use smol_str::SmolStr;
use tracing::{error, warn};
use xc3_model::{
    IndexMapExt,
    material::{
        Texture,
        assignments::{OutputAssignment, OutputAssignments},
    },
    shader_database::{
        Attribute, ChannelXyz, Operation, OperationXyz, OutputExpr, OutputExprXyz, Value, ValueXyz,
    },
};

use crate::{material::ALPHA_TEST_TEXTURE, shader::model::TEXTURE_SAMPLER_COUNT};

const OUT_VAR: &str = "RESULT";
const VAR_PREFIX: &str = "VAR";
const VAR_PREFIX_XYZ: &str = "VAR_XYZ";

static WGSL_REPLACEMENTS: LazyLock<AhoCorasick> = LazyLock::new(|| {
    AhoCorasick::new([
        "let ASSIGN_VARS = 0.0;",
        "let ALPHA_TEST_DISCARD_GENERATED = 0.0;",
        "let FRAGMENT_DISCARD_GENERATED = 0.0;",
        "let ASSIGN_COLOR_GENERATED = 0.0;",
        "let ASSIGN_ETC_GENERATED = 0.0;",
        "let ASSIGN_NORMAL_GENERATED = 0.0;",
        "let ASSIGN_G_LGT_COLOR_GENERATED = 0.0;",
    ])
    .unwrap()
});

/// Generated WGSL model shader code for a material.
#[derive(Debug, Hash, Clone, PartialEq, Eq)]
pub struct ShaderWgsl {
    assignments: String,
    outputs: Vec<String>,
    alpha_test: String,
    fragment_discard: String,
}

impl ShaderWgsl {
    pub fn new(
        output_assignments: &OutputAssignments,
        alpha_test: Option<&Texture>,
        alpha_test_channel_index: usize,
        name_to_index: &mut IndexMap<SmolStr, usize>,
    ) -> Self {
        let assignments = generate_assignments_wgsl(output_assignments, name_to_index);

        let outputs = generate_outputs_wgsl(&output_assignments.output_assignments);

        // Generate empty code if alpha testing is disabled.
        let alpha_test = alpha_test
            .map(|_| generate_alpha_test_wgsl(alpha_test_channel_index, name_to_index))
            .unwrap_or_default();

        // Generate empty code if there is no discard condition.
        let fragment_discard = output_assignments
            .discard_condition
            .map(generate_discard_wgsl)
            .unwrap_or_default();

        Self {
            assignments,
            outputs,
            alpha_test,
            fragment_discard,
        }
    }

    pub fn create_model_shader(&self) -> String {
        let replace_with = &[
            &self.assignments,
            &self.alpha_test,
            &self.fragment_discard,
            // TODO: Avoid these replace calls?
            &self.outputs[0].replace(OUT_VAR, "g_color"),
            &self.outputs[1].replace(OUT_VAR, "g_etc_buffer"),
            &self.outputs[2].replace(OUT_VAR, "g_normal"),
            &self.outputs[3].replace(OUT_VAR, "g_lgt_color"),
        ];

        let mut source = WGSL_REPLACEMENTS.replace_all(crate::shader::model::SOURCE, replace_with);

        // This section is only used for wgsl_to_wgpu reachability analysis and can be removed.
        if let (Some(start), Some(end)) = (
            source.find("let REMOVE_BEGIN = 0.0;"),
            source.find("let REMOVE_END = 0.0;"),
        ) {
            source.replace_range(start..end, "");
        }

        source
    }
}

fn write_expr(
    wgsl: &mut String,
    expr: &OutputExpr,
    name_to_index: &mut IndexMap<SmolStr, usize>,
) -> Option<()> {
    match expr {
        OutputExpr::Func { op, args } => write_func(wgsl, op, args),
        OutputExpr::Value(v) => write_value(wgsl, v, name_to_index),
    }
}

fn write_func(wgsl: &mut String, op: &Operation, args: &[usize]) -> Option<()> {
    let arg0 = args.first();
    let arg1 = args.get(1);
    let arg2 = args.get(2);
    let arg3 = args.get(3);
    let arg4 = args.get(4);
    let arg5 = args.get(5);
    let arg6 = args.get(6);
    let arg7 = args.get(7);

    let a = VAR_PREFIX;
    match op {
        Operation::Unk => return None,
        Operation::Mix => write!(wgsl, "mix({a}{}, {a}{}, {a}{})", arg0?, arg1?, arg2?).unwrap(),
        Operation::Mul => write!(wgsl, "{a}{} * {a}{}", arg0?, arg1?).unwrap(),
        Operation::Div => write!(wgsl, "{a}{} / {a}{}", arg0?, arg1?).unwrap(),
        Operation::Add => write!(wgsl, "{a}{} + {a}{}", arg0?, arg1?).unwrap(),
        Operation::AddNormalX => write!(wgsl,
            "add_normal_maps(create_normal_map({a}{}, {a}{}), create_normal_map({a}{}, {a}{}), {a}{}).x * 0.5 + 0.5",
            arg0?, arg1?, arg2?, arg3?, arg4?
        ).unwrap(),
        Operation::AddNormalY => write!(wgsl,
            "add_normal_maps(create_normal_map({a}{}, {a}{}), create_normal_map({a}{}, {a}{}), {a}{}).y * 0.5 + 0.5",
            arg0?, arg1?, arg2?, arg3?, arg4?
        ).unwrap(),
        Operation::OverlayRatio => write!(wgsl,
            "mix({a}{0}, overlay_blend({a}{0}, {a}{1}), {a}{2})",
            arg0?, arg1?, arg2?
        ).unwrap(),
        Operation::Overlay => write!(wgsl, "overlay_blend({a}{}, {a}{})", arg0?, arg1?).unwrap(),
        Operation::Overlay2 => write!(wgsl, "overlay_blend2({a}{}, {a}{})", arg0?, arg1?).unwrap(),
        Operation::Power => write!(wgsl, "pow({a}{}, {a}{})", arg0?, arg1?).unwrap(),
        Operation::Min => write!(wgsl, "min({a}{}, {a}{})", arg0?, arg1?).unwrap(),
        Operation::Max => write!(wgsl, "max({a}{}, {a}{})", arg0?, arg1?).unwrap(),
        Operation::Clamp => write!(wgsl, "clamp({a}{}, {a}{}, {a}{})", arg0?, arg1?, arg2?).unwrap(),
        Operation::Sub => write!(wgsl, "{a}{} - {a}{}", arg0?, arg1?).unwrap(),
        Operation::Fma => write!(wgsl, "{a}{} * {a}{} + {a}{}", arg0?, arg1?, arg2?).unwrap(),
        Operation::Abs => write!(wgsl, "abs({a}{})", arg0?).unwrap(),
        Operation::Fresnel => write!(wgsl, "fresnel_ratio({a}{}, n_dot_v)", arg0?).unwrap(),
        Operation::MulRatio => write!(wgsl, "mix({a}{0}, {a}{0} * {a}{1}, {a}{2})", arg0?, arg1?, arg2?).unwrap(),
        Operation::Sqrt => write!(wgsl, "sqrt({a}{})", arg0?).unwrap(),
        Operation::TexMatrix => write!(wgsl,
            "dot(vec4({a}{}, {a}{}, 0.0, 1.0), vec4({a}{}, {a}{}, {a}{}, {a}{}))",
            arg0?, arg1?, arg2?, arg3?, arg4?, arg5?
        ).unwrap(),
        Operation::TexParallaxX => write!(wgsl, "{a}{} + uv_parallax(in, {a}{}).x", arg0?, arg1?).unwrap(),
        Operation::TexParallaxY => write!(wgsl, "{a}{} + uv_parallax(in, {a}{}).y", arg0?, arg1?).unwrap(),
        Operation::ReflectX => write!(wgsl,
            "reflect(vec3({a}{}, {a}{}, {a}{}), vec3({a}{}, {a}{}, {a}{})).x",
            arg0?, arg1?, arg2?, arg3?, arg4?, arg5?
        ).unwrap(),
        Operation::ReflectY => write!(wgsl,
            "reflect(vec3({a}{}, {a}{}, {a}{}), vec3({a}{}, {a}{}, {a}{})).y",
            arg0?, arg1?, arg2?, arg3?, arg4?, arg5?
        ).unwrap(),
        Operation::ReflectZ => write!(wgsl,
            "reflect(vec3({a}{}, {a}{}, {a}{}), vec3({a}{}, {a}{}, {a}{})).z",
            arg0?, arg1?, arg2?, arg3?, arg4?, arg5?
        ).unwrap(),
        Operation::Floor => write!(wgsl, "floor({a}{})", arg0?).unwrap(),
        Operation::Select => write!(wgsl, "select({a}{}, {a}{}, {a}{})", arg2?, arg1?, arg0?).unwrap(),
        Operation::Equal => write!(wgsl, "{a}{} == {a}{}", arg0?, arg1?).unwrap(),
        Operation::NotEqual => write!(wgsl, "{a}{} != {a}{}", arg0?, arg1?).unwrap(),
        Operation::Less => write!(wgsl, "{a}{} < {a}{}", arg0?, arg1?).unwrap(),
        Operation::Greater => write!(wgsl, "{a}{} > {a}{}", arg0?, arg1?).unwrap(),
        Operation::LessEqual => write!(wgsl, "{a}{} <= {a}{}", arg0?, arg1?).unwrap(),
        Operation::GreaterEqual => write!(wgsl, "{a}{} >= {a}{}", arg0?, arg1?).unwrap(),
        Operation::Dot4 => write!(wgsl,
            "dot(vec4({a}{}, {a}{}, {a}{}, {a}{}), vec4({a}{}, {a}{}, {a}{}, {a}{}))",
            arg0?, arg1?, arg2?, arg3?, arg4?, arg5?, arg6?, arg7?
        ).unwrap(),
        Operation::NormalMapX => write!(wgsl,
            "apply_normal_map(create_normal_map({a}{}, {a}{}), 1.0, in.tangent.xyz, bitangent.xyz, in.normal.xyz).x",
            arg0?, arg1?
        ).unwrap(),
        Operation::NormalMapY => write!(wgsl,
            "apply_normal_map(create_normal_map({a}{}, {a}{}), 1.0, in.tangent.xyz, bitangent.xyz, in.normal.xyz).y",
            arg0?, arg1?
        ).unwrap(),
        Operation::NormalMapZ => write!(wgsl,
            "apply_normal_map(create_normal_map({a}{}, {a}{}), 1.0, in.tangent.xyz, bitangent.xyz, in.normal.xyz).z",
            arg0?, arg1?
        ).unwrap(),
        Operation::NormalMapIntensityX => write!(wgsl,
            "apply_normal_map(create_normal_map({a}{}, {a}{}), {a}{}, in.tangent.xyz, bitangent.xyz, in.normal.xyz).x",
            arg0?, arg1?, arg2?
        ).unwrap(),
        Operation::NormalMapIntensityY => write!(wgsl,
            "apply_normal_map(create_normal_map({a}{}, {a}{}), {a}{}, in.tangent.xyz, bitangent.xyz, in.normal.xyz).y",
            arg0?, arg1?, arg2?
        ).unwrap(),
        Operation::NormalMapIntensityZ => write!(wgsl,
            "apply_normal_map(create_normal_map({a}{}, {a}{}), {a}{}, in.tangent.xyz, bitangent.xyz, in.normal.xyz).z",
            arg0?, arg1?, arg2?
        ).unwrap(),
        Operation::MonochromeX => write!(wgsl,
            "monochrome({a}{}, {a}{}, {a}{}, {a}{}).x",
            arg0?, arg1?, arg2?, arg3?
        ).unwrap(),
        Operation::MonochromeY => write!(wgsl,
            "monochrome({a}{}, {a}{}, {a}{}, {a}{}).y",
            arg0?, arg1?, arg2?, arg3?
        ).unwrap(),
        Operation::MonochromeZ => write!(wgsl,
            "monochrome({a}{}, {a}{}, {a}{}, {a}{}).z",
            arg0?, arg1?, arg2?, arg3?
        ).unwrap(),
        Operation::Negate => write!(wgsl, "-{a}{}", arg0?).unwrap(),
        // TODO: Pass instance index to fragment shader instead?
        Operation::FurInstanceAlpha => write!(wgsl, "in.vertex_color.a").unwrap(),
        Operation::Float => write!(wgsl, "f32({a}{})", arg0?).unwrap(),
        Operation::Int => write!(wgsl, "i32({a}{})", arg0?).unwrap(),
        Operation::Uint => write!(wgsl, "u32({a}{})", arg0?).unwrap(),
        Operation::Truncate => write!(wgsl, "trunc({a}{})", arg0?).unwrap(),
        Operation::FloatBitsToInt => write!(wgsl, "bitcast<i32>({a}{})", arg0?).unwrap(),
        Operation::FloatBitsToUint => write!(wgsl, "bitcast<u32>({a}{})", arg0?).unwrap(),
        Operation::IntBitsToFloat => write!(wgsl, "bitcast<f32>({a}{})", arg0?).unwrap(),
        Operation::UintBitsToFloat => write!(wgsl, "bitcast<f32>({a}{})", arg0?).unwrap(),
        Operation::InverseSqrt => write!(wgsl, "inverseSqrt({a}{})", arg0?).unwrap(),
        Operation::Not => write!(wgsl, "!{a}{}", arg0?).unwrap(),
        Operation::LeftShift => write!(wgsl, "{a}{} << u32({a}{})", arg0?, arg1?).unwrap(),
        Operation::RightShift => write!(wgsl, "{a}{} >> u32({a}{})", arg0?, arg1?).unwrap(),
        Operation::And => write!(wgsl, "{a}{} && {a}{}", arg0?, arg1?).unwrap(),
        Operation::Or => write!(wgsl, "{a}{} || {a}{}", arg0?, arg1?).unwrap(),
        Operation::BitAnd => write!(wgsl, "{a}{} & {a}{}", arg0?, arg1?).unwrap(),
        Operation::BitOr => write!(wgsl, "{a}{} | {a}{}", arg0?, arg1?).unwrap(),
        Operation::BitXor => write!(wgsl, "{a}{} ^ {a}{}", arg0?, arg1?).unwrap(),
        Operation::PartialDerivativeX => write!(wgsl, "dpdx({a}{})", arg0?).unwrap(),
        Operation::PartialDerivativeY => write!(wgsl, "dpdy({a}{})", arg0?).unwrap(),
        Operation::Exp2 => write!(wgsl, "exp2({a}{})", arg0?).unwrap(),
        Operation::Log2 => write!(wgsl, "log2({a}{})", arg0?).unwrap(),
        Operation::Sin => write!(wgsl, "sin({a}{})", arg0?).unwrap(),
        Operation::Cos => write!(wgsl, "cos({a}{})", arg0?).unwrap(),        
        Operation::NormalizeX => write!(wgsl,
            "normalize(vec3({a}{}, {a}{}, {a}{})).x",
            arg0?, arg1?, arg2?
        ).unwrap(),
        Operation::NormalizeY => write!(wgsl,
            "normalize(vec3({a}{}, {a}{}, {a}{})).y",
            arg0?, arg1?, arg2?
        ).unwrap(),
        Operation::NormalizeZ => write!(wgsl,
            "normalize(vec3({a}{}, {a}{}, {a}{})).z",
            arg0?, arg1?, arg2?
        ).unwrap(),
        Operation::MatMulPointProjX => write!(wgsl,
            "(camera.projection * vec4({a}{}, {a}{}, {a}{}, 1.0)).x",
            arg0?, arg1?, arg2?
        ).unwrap(),
        Operation::MatMulPointProjY => write!(wgsl,
            "(camera.projection * vec4({a}{}, {a}{}, {a}{}, 1.0)).y",
            arg0?, arg1?, arg2?
        ).unwrap(),
        Operation::MatMulPointProjZ => write!(wgsl,
            "(camera.projection * vec4({a}{}, {a}{}, {a}{}, 1.0)).z",
            arg0?, arg1?, arg2?
        ).unwrap(),
        Operation::MatMulPointProjW => write!(wgsl,
            "(camera.projection * vec4({a}{}, {a}{}, {a}{}, 1.0)).w",
            arg0?, arg1?, arg2?
        ).unwrap(),
        // TODO: should the instance transform always be included in the shader?
        Operation::MatMulPointInstanceX => write!(wgsl, "{a}{}", arg0?).unwrap(),
        Operation::MatMulPointInstanceY => write!(wgsl, "{a}{}", arg1?).unwrap(),
        Operation::MatMulPointInstanceZ => write!(wgsl, "{a}{}", arg2?).unwrap(),
        Operation::MatMulVectorInstanceX => write!(wgsl, "{a}{}", arg0?).unwrap(),
        Operation::MatMulVectorInstanceY => write!(wgsl, "{a}{}", arg1?).unwrap(),
        Operation::MatMulVectorInstanceZ => write!(wgsl, "{a}{}", arg2?).unwrap(),
        // TODO: Does skinning normals include the projection transform?
        Operation::SkinVectorX => write!(wgsl, "{a}{}", arg0?).unwrap(),
        Operation::SkinVectorY => write!(wgsl, "{a}{}", arg1?).unwrap(),
        Operation::SkinVectorZ => write!(wgsl, "{a}{}", arg2?).unwrap(),
        // Skinning includes the camera transforms.
        // TODO: Skinning doesn't include the camera projection transform for xcxde?
        Operation::SkinPointX => write!(wgsl,
            "(camera.projection * vec4({a}{}, {a}{}, {a}{}, 1.0)).x", 
            arg0?, arg1?, arg2?
        ).unwrap(),
        Operation::SkinPointY => write!(wgsl,
            "(camera.projection * vec4({a}{}, {a}{}, {a}{}, 1.0)).y", 
            arg0?, arg1?, arg2?
        ).unwrap(),
        Operation::SkinPointZ => write!(wgsl,
            "(camera.projection * vec4({a}{}, {a}{}, {a}{}, 1.0)).z", 
            arg0?, arg1?, arg2?
        ).unwrap(),
        Operation::IsNaN => write!(wgsl, "false").unwrap(), // TODO: does WGSL support isnan?
        Operation::ValInfIntensityX => write!(wgsl,
            "val_inf_intensity(vec3({a}{}, {a}{}, {a}{}), in.val_inf.xyz, {a}{}).x",
            arg0?, arg1?, arg2?, arg3?
        ).unwrap(),
        Operation::ValInfIntensityY => write!(wgsl,
            "val_inf_intensity(vec3({a}{}, {a}{}, {a}{}), in.val_inf.xyz, {a}{}).y",
            arg0?, arg1?, arg2?, arg3?
        ).unwrap(),
        Operation::ValInfIntensityZ => write!(wgsl,
            "val_inf_intensity(vec3({a}{}, {a}{}, {a}{}), in.val_inf.xyz, {a}{}).z",
            arg0?, arg1?, arg2?, arg3?
        ).unwrap(),
    }
    Some(())
}

fn generate_alpha_test_wgsl(
    alpha_test_channel_index: usize,
    name_to_index: &mut IndexMap<SmolStr, usize>,
) -> String {
    let i = name_to_index[ALPHA_TEST_TEXTURE];

    if i < TEXTURE_SAMPLER_COUNT as usize {
        let c = ['x', 'y', 'z', 'w'][alpha_test_channel_index];

        // TODO: Detect the UV attribute to use with alpha testing.
        formatdoc! {"
            if textureSample(textures[{i}], alpha_test_sampler, tex0.xy).{c} <= per_material.alpha_test_ref {{
                discard;
            }}
        "}
    } else {
        error!("Sampler index {i} exceeds supported max of {TEXTURE_SAMPLER_COUNT}");
        String::new()
    }
}

fn generate_discard_wgsl(condition_expr_index: usize) -> String {
    formatdoc! {"
        if {VAR_PREFIX}{condition_expr_index} {{
            discard;
        }}
    "}
}

fn generate_assignments_wgsl(
    assignments: &OutputAssignments,
    name_to_index: &mut IndexMap<SmolStr, usize>,
) -> String {
    let mut wgsl = String::new();

    let (used_exprs, used_exprs_xyz) = find_used_exprs(assignments);

    // Write variables shared by all outputs.
    // Assume that values appear after values they depend on.
    for (i, expr) in assignments.exprs.iter().enumerate() {
        if used_exprs.contains(&i) {
            write!(wgsl, "let {VAR_PREFIX}{i} = ").unwrap();
            if write_expr(&mut wgsl, expr, name_to_index).is_none() {
                // TODO: The default may not be a float?
                write!(&mut wgsl, "0.0").unwrap();
            }
            writeln!(wgsl, ";").unwrap();
        }
    }

    // TODO: Share xyz assignments with all channels?
    for (i, expr) in assignments.exprs_xyz.iter().enumerate() {
        if used_exprs_xyz.contains(&i) {
            write!(wgsl, "let {VAR_PREFIX_XYZ}{i} = ").unwrap();
            if write_expr_xyz(&mut wgsl, expr, name_to_index).is_none() {
                write!(&mut wgsl, "vec3(0.0)").unwrap();
            }
            writeln!(wgsl, ";").unwrap();
        }
    }

    wgsl
}

fn generate_outputs_wgsl(assignments: &[OutputAssignment]) -> Vec<String> {
    // Don't generate code for velocity or depth.
    assignments
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != 3 && *i != 4)
        .map(|(_, assignment)| {
            let mut wgsl = String::new();

            // Write any final assignments.
            if let Some(xyz) = assignment.xyz {
                for c in "xyz".chars() {
                    // TODO: Share xyz assignments with all channels?
                    writeln!(&mut wgsl, "{OUT_VAR}.{c} = {VAR_PREFIX_XYZ}{xyz}.{c};").unwrap();
                }
            } else {
                if let Some(x) = assignment.x {
                    writeln!(&mut wgsl, "{OUT_VAR}.x = {VAR_PREFIX}{x};").unwrap();
                }
                if let Some(y) = assignment.y {
                    writeln!(&mut wgsl, "{OUT_VAR}.y = {VAR_PREFIX}{y};").unwrap();
                }
                if let Some(z) = assignment.z {
                    writeln!(&mut wgsl, "{OUT_VAR}.z = {VAR_PREFIX}{z};").unwrap();
                }
            }

            if let Some(w) = assignment.w {
                writeln!(&mut wgsl, "{OUT_VAR}.w = {VAR_PREFIX}{w};").unwrap();
            }

            wgsl
        })
        .collect()
}

fn write_value(
    wgsl: &mut String,
    value: &Value,
    name_to_index: &mut IndexMap<SmolStr, usize>,
) -> Option<()> {
    match value {
        Value::Texture(t) => {
            match t.name.as_str() {
                "texCol" | "texEtc" | "texNom" | "texDep" | "texSpecular" => write_texture(wgsl, t),
                _ => {
                    let i = name_to_index.entry_index(t.name.clone());

                    if i < TEXTURE_SAMPLER_COUNT as usize {
                        // TODO: Support cube maps.
                        if t.texcoords.len() == 3 {
                            write!(wgsl, "textureSample(textures_d3[{i}], samplers[{i}], ")
                                .unwrap();
                        } else {
                            write!(wgsl, "textureSample(textures[{i}], samplers[{i}], ").unwrap();
                        }
                        write_texture_coordinates(wgsl, &t.texcoords);
                        write!(wgsl, ")").unwrap();
                        write_channel(wgsl, t.channel);
                    } else {
                        error!(
                            "Sampler index {i} exceeds supported max of {TEXTURE_SAMPLER_COUNT}"
                        );
                        return None;
                    }
                }
            }
        }
        Value::Attribute(Attribute { name, channel }) => {
            // TODO: Support more attributes.
            match name.as_str() {
                "vColor" => write_attribute(wgsl, "in.vertex_color", channel),
                "vPos" => write_attribute(wgsl, "in.position", channel),
                "vOldPos" => write_attribute(wgsl, "in.position", channel), // TODO: motion vectors?
                "vNormal" => write_attribute(wgsl, "in.normal", channel),
                "vValInf" => write_attribute(wgsl, "in.val_inf", channel),
                "vTan" => write_attribute(wgsl, "in.tangent", channel),
                "vTex0" => write_attribute(wgsl, "tex0", channel),
                "vTex1" => write_attribute(wgsl, "tex1", channel),
                "vTex2" => write_attribute(wgsl, "tex2", channel),
                "vTex3" => write_attribute(wgsl, "tex3", channel),
                "vTex4" => write_attribute(wgsl, "tex4", channel),
                "vTex5" => write_attribute(wgsl, "tex5", channel),
                "vTex6" => write_attribute(wgsl, "tex6", channel),
                "vTex7" => write_attribute(wgsl, "tex7", channel),
                "vTex8" => write_attribute(wgsl, "tex8", channel),
                "vBlend" => write_attribute(wgsl, "in.blend", channel),
                "is_back_facing" => write!(wgsl, "!front_facing").unwrap(),
                // The database uses "vBitan" to represent calculated bitangent attributes.
                "vBitan" => write_attribute(wgsl, "bitangent", channel),
                "undef" => write!(wgsl, "0").unwrap(),
                "check_depth" => write!(wgsl, "false").unwrap(), // TODO: proper depth decoding for all games
                "gl_InstanceID" => write!(wgsl, "0").unwrap(),   // TODO: proper instancing support?
                _ => {
                    if let Some(c) = channel {
                        error!("Unsupported attribute {name}.{c}");
                    } else {
                        error!("Unsupported attribute {name}");
                    }
                    return None;
                }
            }
        }
        Value::Parameter(p) => {
            // TODO: support other uniform buffers for all games
            // TODO: share code with xyz since only the channel is different?
            match p.name.as_str() {
                "U_Mate" => {
                    write_parameter(wgsl, "u_mate", &p.field, p.index, p.index2, p.channel);
                }
                "U_Static" => match p.field.as_str() {
                    "gmView" => {
                        write_parameter(wgsl, "camera", "view", p.index, p.index2, p.channel)
                    }
                    "gmProj" => {
                        write_parameter(wgsl, "camera", "projection", p.index, p.index2, p.channel)
                    }
                    "gmViewProj" => write_parameter(
                        wgsl,
                        "camera",
                        "view_projection",
                        p.index,
                        p.index2,
                        p.channel,
                    ),
                    "gmInvView" => {
                        write_parameter(wgsl, "camera", "view_inv", p.index, p.index2, p.channel)
                    }
                    _ => {
                        error!("Unsupported parameter {p}");
                        return None;
                    }
                },
                "U_Mdl" => match p.field.as_str() {
                    "gmWorldView" => {
                        write_parameter(wgsl, "camera", "view", p.index, p.index2, p.channel)
                    }
                    _ => {
                        error!("Unsupported parameter {p}");
                        return None;
                    }
                },
                _ => {
                    error!("Unsupported parameter {p}");
                    return None;
                }
            }
        }
        Value::Float(f) => {
            if f.to_float().is_finite() {
                write!(wgsl, "{:?}", f.to_float()).unwrap()
            } else {
                error!("Unsupported float literal {f:?}");
                return None;
            }
        }
        Value::Int(i) => write!(wgsl, "{i}i").unwrap(),
        Value::Uint(u) => write!(wgsl, "{u}u").unwrap(),
        Value::Bool(b) => write!(wgsl, "{b}").unwrap(),
    }
    Some(())
}

fn write_texture(wgsl: &mut String, t: &xc3_model::shader_database::Texture) {
    write!(wgsl, "textureSample({}, tex_sampler, ", t.name.to_snake()).unwrap();
    write_texture_coordinates(wgsl, &t.texcoords);
    write!(wgsl, ")").unwrap();
    write_channel(wgsl, t.channel);
}

fn write_parameter(
    wgsl: &mut String,
    buffer: &str,
    field: &str,
    index: Option<usize>,
    index2: Option<usize>,
    channel: Option<char>,
) {
    write!(wgsl, "{buffer}.{}", field.to_snake()).unwrap();
    // All fields are declared as arrays, so convert "b.f.x" to "b.f[0].x".
    write_index(wgsl, index);
    if let Some(i) = index2 {
        write_index(wgsl, Some(i));
    }
    write_channel(wgsl, channel);
}

fn write_attribute(wgsl: &mut String, name: &str, channel: &Option<char>) {
    write!(wgsl, "{name}").unwrap();
    write_channel(wgsl, *channel);
}

fn write_texture_coordinates(wgsl: &mut String, coords: &[usize]) {
    match coords {
        [u, v] => write!(wgsl, "vec2({VAR_PREFIX}{u}, {VAR_PREFIX}{v})").unwrap(),
        [u, v, w] => write!(
            wgsl,
            "vec3({VAR_PREFIX}{u}, {VAR_PREFIX}{v}, {VAR_PREFIX}{w})"
        )
        .unwrap(),
        _ => {
            write!(wgsl, "vec2(0.0)").unwrap();
            error!("Unexpected texture coordinates {coords:?}");
        }
    }
}

fn write_index(wgsl: &mut String, i: Option<usize>) {
    if let Some(i) = i {
        write!(wgsl, "[u32({VAR_PREFIX}{i})]").unwrap();
    } else {
        // All fields are declared as arrays, so convert "b.f.x" to "b.f[0].x".
        write!(wgsl, "[0]").unwrap();
    }
}

fn write_channel(wgsl: &mut String, c: Option<char>) {
    if let Some(c) = c {
        write!(wgsl, ".{c}").unwrap();
    }
}

fn write_expr_xyz(
    wgsl: &mut String,
    expr: &OutputExprXyz,
    name_to_index: &mut IndexMap<SmolStr, usize>,
) -> Option<()> {
    match expr {
        OutputExprXyz::Func { op, args, channel } => write_func_xyz(wgsl, op, args, *channel),
        OutputExprXyz::Value(v) => write_value_xyz(wgsl, v, name_to_index),
    }
}

fn write_func_xyz(
    wgsl: &mut String,
    op: &OperationXyz,
    args: &[usize],
    channel: Option<ChannelXyz>,
) -> Option<()> {
    let arg0 = args.first();
    let arg1 = args.get(1);
    let arg2 = args.get(2);

    // TODO: Will these operations all work with xyz inputs?
    let a = VAR_PREFIX_XYZ;
    match op {
        OperationXyz::Unk => return None,
        OperationXyz::Mix => write!(wgsl, "mix({a}{}, {a}{}, {a}{})", arg0?, arg1?, arg2?).unwrap(),
        OperationXyz::Mul => write!(wgsl, "({a}{} * {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::Div => write!(wgsl, "({a}{} / {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::Add => write!(wgsl, "({a}{} + {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::OverlayRatio => write!(
            wgsl,
            "mix({a}{0}, overlay_blend_xyz({a}{0}, {a}{1}), {a}{2})",
            arg0?, arg1?, arg2?
        )
        .unwrap(),
        OperationXyz::Overlay => {
            write!(wgsl, "overlay_blend_xyz({a}{}, {a}{})", arg0?, arg1?).unwrap()
        }
        OperationXyz::Overlay2 => {
            write!(wgsl, "overlay_blend2_xyz({a}{}, {a}{})", arg0?, arg1?).unwrap()
        }
        OperationXyz::Power => write!(wgsl, "pow({a}{}, {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::Min => write!(wgsl, "min({a}{}, {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::Max => write!(wgsl, "max({a}{}, {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::Clamp => {
            write!(wgsl, "clamp({a}{}, {a}{}, {a}{})", arg0?, arg1?, arg2?).unwrap()
        }
        OperationXyz::Sub => write!(wgsl, "({a}{} - {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::Fma => write!(wgsl, "({a}{} * {a}{} + {a}{})", arg0?, arg1?, arg2?).unwrap(),
        OperationXyz::Abs => write!(wgsl, "abs({a}{})", arg0?).unwrap(),
        OperationXyz::Fresnel => write!(wgsl, "fresnel_ratio_xyz({a}{}, n_dot_v)", arg0?).unwrap(),
        OperationXyz::MulRatio => write!(
            wgsl,
            "mix({a}{0}, {a}{0} * {a}{1}, {a}{2})",
            arg0?, arg1?, arg2?
        )
        .unwrap(),
        OperationXyz::Sqrt => write!(wgsl, "sqrt({a}{})", arg0?).unwrap(),
        OperationXyz::Reflect => write!(wgsl, "reflect({a}{}, {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::Floor => write!(wgsl, "floor({a}{})", arg0?).unwrap(),
        OperationXyz::Select => {
            write!(wgsl, "select({a}{}, {a}{}, {a}{})", arg2?, arg1?, arg0?).unwrap()
        }
        OperationXyz::Equal => write!(wgsl, "({a}{} == {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::NotEqual => write!(wgsl, "({a}{} != {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::Less => write!(wgsl, "({a}{} < {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::Greater => write!(wgsl, "({a}{} > {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::LessEqual => write!(wgsl, "({a}{} <= {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::GreaterEqual => write!(wgsl, "({a}{} >= {a}{})", arg0?, arg1?).unwrap(),
        OperationXyz::NormalMap => write!(wgsl,
            "apply_normal_map(create_normal_map({a}{}.x, {a}{}.y), 1.0, in.tangent.xyz, bitangent.xyz, in.normal.xyz).xyz",
            arg0?, arg1?
        ).unwrap(),
        OperationXyz::NormalMapIntensity => write!(wgsl,
            "apply_normal_map(create_normal_map({a}{}.x, {a}{}.y), {a}{}.x, in.tangent.xyz, bitangent.xyz, in.normal.xyz).xyz",
            arg0?, arg1?, arg2?
        ).unwrap(),
        OperationXyz::Monochrome => write!(
            wgsl,
            "monochrome({a}{0}.x, {a}{0}.y, {a}{0}.z, {a}{1}.x)",
            arg0?, arg1?,
        )
        .unwrap(),
        OperationXyz::Negate => write!(wgsl, "(-{a}{})", arg0?).unwrap(),
        OperationXyz::Float => write!(wgsl, "vec3<f32>({a}{})", arg0?).unwrap(),
        OperationXyz::Int => write!(wgsl, "vec3<i32>({a}{})", arg0?).unwrap(),
        OperationXyz::Uint => write!(wgsl, "vec3<u32>({a}{})", arg0?).unwrap(),
        OperationXyz::Truncate => write!(wgsl, "trunc({a}{})", arg0?).unwrap(),
        OperationXyz::FloatBitsToInt => write!(wgsl, "bitcast<i32>({a}{})", arg0?).unwrap(),
        OperationXyz::FloatBitsToUint => write!(wgsl, "bitcast<u32>({a}{})", arg0?).unwrap(),
        OperationXyz::IntBitsToFloat => write!(wgsl, "bitcast<f32>({a}{})", arg0?).unwrap(),
        OperationXyz::UintBitsToFloat => write!(wgsl, "bitcast<f32>({a}{})", arg0?).unwrap(),
        OperationXyz::InverseSqrt => write!(wgsl, "inverseSqrt({a}{})", arg0?).unwrap(),
        OperationXyz::Not => write!(wgsl, "(!{a}{})", arg0?).unwrap(),
        OperationXyz::LeftShift => write!(wgsl, "({a}{} << u32({a}{}))", arg0?, arg1?).unwrap(),
        OperationXyz::RightShift => write!(wgsl, "({a}{} >> u32({a}{}))", arg0?, arg1?).unwrap(),
        OperationXyz::Exp2 => write!(wgsl, "exp2({a}{})", arg0?).unwrap(),
        OperationXyz::Log2 => write!(wgsl, "log2({a}{})", arg0?).unwrap(),
        OperationXyz::Sin => write!(wgsl, "sin({a}{})", arg0?).unwrap(),
        OperationXyz::Cos => write!(wgsl, "cos({a}{})", arg0?).unwrap(),
        OperationXyz::Normalize => write!(wgsl, "normalize({a}{})", arg0?).unwrap(),
        // Assume skinning is already applied.
        OperationXyz::SkinVector => write!(wgsl, "{a}{}", arg0?).unwrap(),
        OperationXyz::SkinPoint => write!(wgsl, "{a}{}", arg0?).unwrap(),
        OperationXyz::ValInfIntensity => write!(wgsl,
            "val_inf_intensity({a}{}, in.val_inf.xyz, {a}{}.x)",
            arg0?, arg1?
        ).unwrap(),
    }
    write!(wgsl, "{}", channel_xyz_wgsl(channel)).unwrap();
    Some(())
}

fn write_value_xyz(
    wgsl: &mut String,
    value: &ValueXyz,
    name_to_index: &mut IndexMap<SmolStr, usize>,
) -> Option<()> {
    match value {
        ValueXyz::Texture(t) => {
            match t.name.as_str() {
                "texCol" | "texEtc" | "texNom" | "texDep" | "texSpecular" => {
                    write_texture_xyz(wgsl, t)
                }
                _ => {
                    let i = name_to_index.entry_index(t.name.clone());

                    if i < TEXTURE_SAMPLER_COUNT as usize {
                        let channels = channel_xyz_wgsl(t.channel);
                        // TODO: Support cube maps.
                        if t.texcoords.len() == 3 {
                            write!(wgsl, "textureSample(textures_d3[{i}], samplers[{i}], ")
                                .unwrap();
                        } else {
                            write!(wgsl, "textureSample(textures[{i}], samplers[{i}], ").unwrap();
                        }
                        write_texture_coordinates(wgsl, &t.texcoords);
                        write!(wgsl, "){channels}").unwrap();
                        Some(())
                    } else {
                        error!(
                            "Sampler index {i} exceeds supported max of {TEXTURE_SAMPLER_COUNT}"
                        );
                        None
                    }
                }
            }
        }
        ValueXyz::Attribute(a) => {
            // TODO: Support more attributes.
            let c = channel_xyz_wgsl(a.channel);
            match a.name.as_str() {
                "vColor" => write!(wgsl, "in.vertex_color{c}").unwrap(),
                "vPos" => write!(wgsl, "in.position{c}").unwrap(),
                "vOldPos" => write!(wgsl, "in.position{c}").unwrap(), // TODO: motion vectors?
                "vNormal" => write!(wgsl, "in.normal{c}").unwrap(),
                "vValInf" => write!(wgsl, "in.val_inf{c}").unwrap(),
                "vTan" => write!(wgsl, "in.tangent{c}").unwrap(),
                "vTex0" => write!(wgsl, "tex0{c}").unwrap(),
                "vTex1" => write!(wgsl, "tex1{c}").unwrap(),
                "vTex2" => write!(wgsl, "tex2{c}").unwrap(),
                "vTex3" => write!(wgsl, "tex3{c}").unwrap(),
                "vTex4" => write!(wgsl, "tex4{c}").unwrap(),
                "vTex5" => write!(wgsl, "tex5{c}").unwrap(),
                "vTex6" => write!(wgsl, "tex6{c}").unwrap(),
                "vTex7" => write!(wgsl, "tex7{c}").unwrap(),
                "vTex8" => write!(wgsl, "tex8{c}").unwrap(),
                "vBlend" => write!(wgsl, "in.blend{c}").unwrap(),
                // The database uses "vBitan" to represent calculated bitangent attributes.
                "vBitan" => write!(wgsl, "bitangent{c}").unwrap(),
                "undef" => write!(wgsl, "0").unwrap(),
                _ => {
                    warn!("Unsupported attribute {a}");
                    return None;
                }
            }
            Some(())
        }
        ValueXyz::Parameter(p) => {
            match p.name.as_str() {
                "U_Mate" => {
                    // TODO: support other uniform buffers for all games
                    write!(wgsl, "u_mate.{}", p.field.to_snake()).unwrap();
                    // All fields are declared as arrays, so convert "b.f.x" to "b.f[0].x".
                    write_index(wgsl, p.index);
                    if let Some(i) = p.index2 {
                        write_index(wgsl, Some(i));
                    }
                    let channels = channel_xyz_wgsl(p.channel);
                    write!(wgsl, "{channels}").unwrap();
                    Some(())
                }
                _ => {
                    error!("Unsupported parameter {p}");
                    None
                }
            }
        }
        ValueXyz::Float(f) => {
            if f.iter().all(|f| f.to_float().is_finite()) {
                write!(
                    wgsl,
                    "vec3({:?}, {:?}, {:?})",
                    f[0].to_float(),
                    f[1].to_float(),
                    f[2].to_float()
                )
                .unwrap();
                Some(())
            } else {
                error!("Unsupported float literals {f:?}");
                None
            }
        }
    }
}

fn write_texture_xyz(wgsl: &mut String, t: &xc3_model::shader_database::TextureXyz) -> Option<()> {
    let channels = channel_xyz_wgsl(t.channel);
    write!(wgsl, "textureSample({}, tex_sampler, ", t.name.to_snake()).unwrap();
    write_texture_coordinates(wgsl, &t.texcoords);
    write!(wgsl, "){channels}").unwrap();
    Some(())
}

fn channel_xyz_wgsl(c: Option<ChannelXyz>) -> &'static str {
    c.map(|c| match c {
        ChannelXyz::Xyz => ".xyz",
        ChannelXyz::X => ".xxx",
        ChannelXyz::Y => ".yyy",
        ChannelXyz::Z => ".zzz",
        ChannelXyz::W => ".www",
    })
    .unwrap_or_default()
}

fn find_used_exprs(assignments: &OutputAssignments) -> (BTreeSet<usize>, BTreeSet<usize>) {
    let mut used_exprs = BTreeSet::new();
    let mut used_exprs_xyz = BTreeSet::new();

    for (i, assignment) in assignments.output_assignments.iter().enumerate() {
        if i != 3 && i != 4 {
            if let Some(i) = assignment.xyz {
                visit_exprs_xyz(
                    i,
                    &assignments.exprs,
                    &assignments.exprs_xyz,
                    &mut used_exprs,
                    &mut used_exprs_xyz,
                );
            } else {
                if let Some(i) = assignment.x {
                    visit_exprs(i, &assignments.exprs, &mut used_exprs);
                }
                if let Some(i) = assignment.y {
                    visit_exprs(i, &assignments.exprs, &mut used_exprs);
                }
                if let Some(i) = assignment.z {
                    visit_exprs(i, &assignments.exprs, &mut used_exprs);
                }
            }

            if let Some(i) = assignment.w {
                visit_exprs(i, &assignments.exprs, &mut used_exprs);
            }
        }
    }

    if let Some(i) = assignments.discard_condition {
        visit_exprs(i, &assignments.exprs, &mut used_exprs);
    }

    (used_exprs, used_exprs_xyz)
}

fn visit_exprs(i: usize, exprs: &[OutputExpr], visited: &mut BTreeSet<usize>) {
    if visited.insert(i) {
        match &exprs[i] {
            OutputExpr::Value(v) => match v {
                Value::Texture(t) => {
                    for arg in &t.texcoords {
                        visit_exprs(*arg, exprs, visited);
                    }
                }
                Value::Parameter(p) => {
                    if let Some(i) = p.index {
                        visit_exprs(i, exprs, visited);
                    }
                    if let Some(i) = p.index2 {
                        visit_exprs(i, exprs, visited);
                    }
                }
                _ => (),
            },
            OutputExpr::Func { args, .. } => {
                for arg in args {
                    visit_exprs(*arg, exprs, visited);
                }
            }
        }
    }
}

fn visit_exprs_xyz(
    xyz: usize,
    exprs: &[OutputExpr],
    exprs_xyz: &[OutputExprXyz],
    visited: &mut BTreeSet<usize>,
    visited_xyz: &mut BTreeSet<usize>,
) {
    if visited_xyz.insert(xyz) {
        match &exprs_xyz[xyz] {
            OutputExprXyz::Value(v) => match v {
                ValueXyz::Texture(t) => {
                    for arg in &t.texcoords {
                        visit_exprs(*arg, exprs, visited);
                    }
                }
                ValueXyz::Parameter(p) => {
                    if let Some(i) = p.index {
                        visit_exprs(i, exprs, visited);
                    }
                    if let Some(i) = p.index2 {
                        visit_exprs(i, exprs, visited);
                    }
                }
                _ => (),
            },
            OutputExprXyz::Func { args, .. } => {
                for arg in args {
                    visit_exprs_xyz(*arg, exprs, exprs_xyz, visited, visited_xyz);
                }
            }
        }
    }
}
