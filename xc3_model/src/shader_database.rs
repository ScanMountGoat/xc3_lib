//! Database for compiled shader metadata for more accurate rendering.
//!
//! In game shaders are precompiled and embedded in files like `.wismt`.
//! These types represent compiled shader instructions as a graph for
//! to make it easier to generate shader code or material nodes in applications.
//!
//! Shader database files should be generated using the xc3_shader CLI tool.
//! Applications can parse the data with [ShaderDatabase::from_file]
//! to avoid needing to generate this data at runtime.

use std::{
    collections::BTreeMap,
    io::{Read, Seek, Write},
    path::Path,
};

use smol_str::SmolStr;
use strum::{Display, FromRepr};

use crate::{
    F32Bits,
    error::{LoadShaderDatabaseError, SaveShaderDatabaseError},
};

mod io;

// Faster than the default hash implementation.
type IndexMap<K, V> = indexmap::IndexMap<K, V, ahash::RandomState>;

/// Metadata for the assigned shaders for all models and maps in a game dump.
#[derive(Debug, PartialEq, Clone)]
pub struct ShaderDatabase(io::ShaderDatabaseIndexed);

impl ShaderDatabase {
    /// Read the database from `reader`.
    pub fn read<R: Read + Seek>(reader: &mut R) -> Result<Self, LoadShaderDatabaseError> {
        let indexed = io::ShaderDatabaseIndexed::read(reader)?;
        Ok(Self(indexed))
    }

    /// Load the database data from `path`.
    #[tracing::instrument(skip_all)]
    pub fn from_file<P: AsRef<Path>>(path: P) -> Result<Self, LoadShaderDatabaseError> {
        // Avoid converting the indexed database to improve load times.
        // Most uses cases will only need data for a single model or map.
        let indexed = io::ShaderDatabaseIndexed::from_file(path)?;
        Ok(Self(indexed))
    }

    /// Serialize and save the database data to `path`.
    pub fn write<W: Write + Seek>(&self, writer: &mut W) -> Result<(), SaveShaderDatabaseError> {
        self.0.write(writer)?;
        Ok(())
    }

    /// Serialize and save the database data to `path`.
    pub fn save<P: AsRef<Path>>(&self, path: P) -> Result<(), SaveShaderDatabaseError> {
        self.0.save(path)?;
        Ok(())
    }

    /// Get the shader information for the specified shader program.
    pub fn get(&self, hash: ProgramHash) -> Option<ShaderProgram> {
        self.0.get(hash)
    }

    /// Return all the programs in the database.
    /// Consider calling [Self::get] instead when not using all programs.
    pub fn shader_programs(&self) -> BTreeMap<ProgramHash, ShaderProgram> {
        self.0.shader_programs()
    }

    /// Create the internal database representation from non indexed data.
    pub fn from_programs(programs: BTreeMap<ProgramHash, ShaderProgram>) -> Self {
        Self(io::ShaderDatabaseIndexed::from_programs(programs))
    }

    /// Create a new database with combined entries from `other`.
    pub fn merge(self, others: impl Iterator<Item = Self>) -> Self {
        Self(self.0.merge(others.into_iter().map(|o| o.0)))
    }
}

/// Unique identifier for compiled shader program data.
///
/// This assumes no collisions since storing the program binary itself is costly.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone, Copy)]
pub struct ProgramHash(u32);

impl ProgramHash {
    /// Hash a legacy shader program.
    pub fn from_mths(mths: &xc3_lib::mths::Mths) -> Self {
        // Assume no hash collisions and discard the bytes for better performance.
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(&mths.data);
        Self(hasher.finalize())
    }

    /// Hash a shader program.
    pub fn from_spch_program(
        program: &xc3_lib::spch::ShaderProgram,
        vertex: &Option<xc3_lib::spch::ShaderBinary>,
        fragment: &Option<xc3_lib::spch::ShaderBinary>,
    ) -> Self {
        // Hash both code and metadata since programs with the same code
        // can have slightly different uniforms, buffers, etc.
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(&program.program_data);

        if let Some(fragment) = fragment {
            hasher.update(&fragment.program_binary);
        }
        if let Some(vertex) = vertex {
            hasher.update(&vertex.program_binary);
        }

        // Assume no hash collisions and discard the bytes for better performance.
        Self(hasher.finalize())
    }
}

/// A single shader program with a vertex and fragment shader.
#[derive(Debug, PartialEq, Clone, Default)]
pub struct ShaderProgram {
    /// Indices into [exprs](#structfield.exprs) for values assigned to a fragment output.
    ///
    /// This assignment information is needed to accurately recreate the G-Buffer texture values.
    /// Renderers can generate unique shaders for each model like xc3_wgpu.
    /// Node based editors like Blender's shader editor should use these values
    /// to determine how to construct node groups.
    pub output_exprs: IndexMap<SmolStr, usize>,

    // TODO: Index into exprs as well
    /// The parameter multiplied by vertex alpha to determine outline width.
    pub outline_width: Option<Value>,

    /// Index into [exprs](#structfield.exprs) for the fragment discard condition.
    pub discard_condition: Option<usize>,

    /// Unique exprs used for this program.
    pub exprs: Vec<OutputExpr>,

    /// Indices into [exprs_xyz](#structfield.exprs_xyz) for values assigned to the XYZ channels of a fragment output.
    ///
    /// This only contains values if the XYZ channels can be successfully merged.
    pub output_exprs_xyz: IndexMap<SmolStr, usize>,

    /// Unique merged XYZ exprs used for this program.
    pub exprs_xyz: Vec<OutputExprXyz>,
}

/// A single access to a constant or global resource like a texture.
#[cfg_attr(feature = "arbitrary", derive(arbitrary::Arbitrary))]
#[derive(Debug, PartialEq, Eq, Hash, Clone)]
pub enum Value {
    Int(i32),
    Uint(u32),
    Float(F32Bits),
    Bool(bool),
    Parameter(Parameter),
    Texture(Texture),
    Attribute(Attribute),
}

/// A single buffer access like `UniformBuffer.field[0][1].y` or `UniformBuffer.field.y` in GLSL.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Clone)]
pub struct Parameter {
    pub name: SmolStr,
    pub field: SmolStr,
    pub index: Option<usize>,
    pub index2: Option<usize>,
    pub channel: Option<char>,
}

/// A single texture access like `texture(s0, tex0.xy).rgb` in GLSL.
#[derive(Debug, PartialEq, Eq, Hash, Clone)]
pub struct Texture {
    pub name: SmolStr,
    /// Indices into [exprs](struct.ShaderProgram.html#structfield.exprs)
    /// for texture coordinate values used for the texture function call.
    pub texcoords: Vec<usize>,
    pub channel: Option<char>,
}

/// A single input attribute like `in_attr0.x` in GLSL.
#[derive(Debug, PartialEq, Eq, Hash, Clone)]
pub struct Attribute {
    pub name: SmolStr,
    pub channel: Option<char>,
}

/// A function or operation applied to one or more [OutputExpr].
#[cfg_attr(feature = "arbitrary", derive(arbitrary::Arbitrary))]
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy, Display, FromRepr, Default)]
pub enum Operation {
    /// An unsupported operation or function call.
    #[default]
    Unk,
    /// `mix(arg0, arg1, arg2)`
    Mix,
    /// `arg0 * arg1`
    Mul,
    /// `arg0 / arg1`
    Div,
    /// `arg0 + arg1`
    Add,
    /// `arg0 - arg1`
    Sub,
    /// `fma(arg0, arg1, arg2)` or `arg0 * arg1 + arg2`
    Fma,
    /// `mix(arg0, arg0 * arg1, arg2)`
    MulRatio,
    /// Blend mode `add_normal(n1_x, n1_y, n2_x, n2_y, ratio).x` similar to "Reoriented Normal Mapping" (RNM).
    AddNormalX,
    /// Blend mode `add_normal(n1_x, n1_y, n2_x, n2_y, ratio).y` similar to "Reoriented Normal Mapping" (RNM).
    AddNormalY,
    /// `overlay(arg0, arg1)`.
    Overlay,
    /// `overlay2(arg0, arg1)`.
    Overlay2,
    /// `mix(arg0, overlay(arg0, arg1), arg2)`.
    OverlayRatio,
    /// `pow(arg0, arg1)`
    Power,
    /// `min(arg0, arg1)`
    Min,
    /// `max(arg0, arg1)`
    Max,
    /// `clamp(arg0, arg1, arg2)`
    Clamp,
    /// `abs(arg0)`
    Abs,
    /// `pow(1.0 - n_dot_v, arg0 * 5.0)`
    Fresnel,
    /// `sqrt(arg0)`
    Sqrt,
    /// `dot(vec4(arg0, arg1, 0.0, 1.0), (arg2, arg3, arg4, arg5))`
    TexMatrix,
    /// `arg0 + arg1 * 0.7 * (normal.x * tangent.x - normal.x * bitangent.x)`
    TexParallaxX,
    /// `arg0 + arg1 * 0.7 * (normal.x * tangent.y - normal.x * bitangent.y)`
    TexParallaxY,
    /// `reflect(vec3(arg0, arg1, arg2), vec3(arg3, arg4, arg5)).x`
    ReflectX,
    /// `reflect(vec3(arg0, arg1, arg2), vec3(arg3, arg4, arg5)).y`
    ReflectY,
    /// `reflect(vec3(arg0, arg1, arg2), vec3(arg3, arg4, arg5)).z`
    ReflectZ,
    /// `floor(arg0)`
    Floor,
    /// `if arg0 { arg1 } else { arg2 }` or `select(arg2, arg1, arg0)`
    Select,
    /// `arg0 == arg1`
    Equal,
    /// `arg0 != arg1`
    NotEqual,
    /// `arg0 < arg1`
    Less,
    /// `arg0 > arg1`
    Greater,
    /// `arg0 <= arg1`
    LessEqual,
    /// `arg0 >= arg1`
    GreaterEqual,
    /// `dot(vec4(arg0, arg1, arg2, arg3), vec4(arg4, arg5, arg6, arg7))`
    Dot4,
    /// `apply_normal_map(create_normal_map(arg0, arg1), 1.0, tangent.xyz, bitangent.xyz, normal.xyz).x`
    NormalMapX,
    /// `apply_normal_map(create_normal_map(arg0, arg1), 1.0, tangent.xyz, bitangent.xyz, normal.xyz).y`
    NormalMapY,
    /// `apply_normal_map(create_normal_map(arg0, arg1), 1.0, tangent.xyz, bitangent.xyz, normal.xyz).z`
    NormalMapZ,
    /// `apply_normal_map(create_normal_map(arg0, arg1), arg2, tangent.xyz, bitangent.xyz, normal.xyz).x`
    NormalMapIntensityX,
    /// `apply_normal_map(create_normal_map(arg0, arg1), arg2, tangent.xyz, bitangent.xyz, normal.xyz).y`
    NormalMapIntensityY,
    /// `apply_normal_map(create_normal_map(arg0, arg1), arg2, tangent.xyz, bitangent.xyz, normal.xyz).z`
    NormalMapIntensityZ,
    /// `monochrome(arg0, arg1, arg2, arg3).x`
    MonochromeX,
    /// `monochrome(arg0, arg1, arg2, arg3).y`
    MonochromeY,
    /// `monochrome(arg0, arg1, arg2, arg3).z`
    MonochromeZ,
    /// `-arg0`
    Negate,
    /// `fur_instance_alpha(instance_index, arg0)`
    FurInstanceAlpha,
    /// `float(arg0)`
    Float,
    /// `int(arg0)`
    Int,
    /// `uint(arg0)`
    Uint,
    /// `trunc(arg0)`
    Truncate,
    /// `floatBitsToInt(arg0)`
    FloatBitsToInt,
    /// `floatBitsToUint(arg0)`
    FloatBitsToUint,
    /// `intBitsToFloat(arg0)`
    IntBitsToFloat,
    /// `uintBitsToFloat(arg0)`
    UintBitsToFloat,
    /// `inversesqrt(arg0)`
    InverseSqrt,
    /// `!arg0`
    Not,
    /// `arg0 << arg1`
    LeftShift,
    /// `arg0 >> arg1`
    RightShift,
    /// `arg0 && arg1`
    And,
    /// `arg0 || arg1`
    Or,
    /// `arg0 & arg1`
    BitAnd,
    /// `arg0 | arg1`
    BitOr,
    /// `arg0 ^ arg1`
    BitXor,
    /// `dFdx(arg0)` or `dpdx(arg0)`
    PartialDerivativeX,
    /// `dFdy(arg0)` or `dpdy(arg0)`
    PartialDerivativeY,
    /// `exp2(arg0)`
    Exp2,
    /// `log2(arg0)`
    Log2,
    /// `sin(arg0)`
    Sin,
    /// `cos(arg0)`
    Cos,
    /// `normalize(vec3(arg0, arg1, arg2)).x`
    NormalizeX,
    /// `normalize(vec3(arg0, arg1, arg2)).y`
    NormalizeY,
    /// `normalize(vec3(arg0, arg1, arg2)).z`
    NormalizeZ,
    // TODO: Is there a better way to represent attribute transforms?
    /// `(projection * vec4(arg0, arg1, arg2, 1.0)).x`
    MatMulPointProjX,
    /// `(projection * vec4(arg0, arg1, arg2, 1.0)).y`
    MatMulPointProjY,
    /// `(projection * vec4(arg0, arg1, arg2, 1.0)).z`
    MatMulPointProjZ,
    /// `(projection * vec4(arg0, arg1, arg2, 1.0)).w`
    MatMulPointProjW,
    /// `(instance_transform * vec4(arg0, arg1, arg2, arg3)).x`
    MatMulPointInstanceX,
    /// `(instance_transform * vec4(arg0, arg1, arg2, arg3)).y`
    MatMulPointInstanceY,
    /// `(instance_transform * vec4(arg0, arg1, arg2, arg3)).z`
    MatMulPointInstanceZ,
    /// `(instance_transform * vec4(arg0, arg1, arg2, 0.0)).x`
    MatMulVectorInstanceX,
    /// `(instance_transform * vec4(arg0, arg1, arg2, 0.0)).y`
    MatMulVectorInstanceY,
    /// `(instance_transform * vec4(arg0, arg1, arg2, 0.0)).z`
    MatMulVectorInstanceZ,
    SkinVectorX,
    SkinVectorY,
    SkinVectorZ,
    SkinPointX,
    SkinPointY,
    SkinPointZ,
    /// `isnan(arg0)`
    IsNaN,
    /// `apply_val_inf(arg0, arg1, arg2, arg3).x`
    ValInfIntensityX,
    /// `apply_val_inf(arg0, arg1, arg2, arg3).y`
    ValInfIntensityY,
    /// `apply_val_inf(arg0, arg1, arg2, arg3).z`
    ValInfIntensityZ,
}

/// A tree of computations with [Value] for the leaf values.
#[cfg_attr(feature = "arbitrary", derive(arbitrary::Arbitrary))]
#[derive(Debug, PartialEq, Eq, Hash, Clone)]
pub enum OutputExpr {
    /// A single value.
    Value(Value),
    /// An operation applied to one or more [OutputExpr].
    Func {
        /// The operation this function performs.
        op: Operation,
        /// Indices into [exprs](struct.ShaderProgram.html#structfield.exprs) for the function argument list `[arg0, arg1, ...]`.
        args: Vec<usize>,
    },
}

impl Default for OutputExpr {
    fn default() -> Self {
        Self::Func {
            op: Operation::Unk,
            args: Vec::new(),
        }
    }
}

impl std::fmt::Display for OutputExpr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OutputExpr::Value(d) => write!(f, "{d}"),
            OutputExpr::Func { op, args } => {
                let args: Vec<_> = args.iter().map(|a| format!("var{a}")).collect();
                write!(f, "{op}({})", args.join(", "))
            }
        }
    }
}

impl std::fmt::Display for Attribute {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.name, channels(self.channel))
    }
}

impl std::fmt::Display for Parameter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}{}{}{}{}",
            self.name,
            if self.field.is_empty() {
                String::new()
            } else {
                format!(".{}", self.field)
            },
            self.index.map(|i| format!("[var{i}]")).unwrap_or_default(),
            self.index2.map(|i| format!("[var{i}]")).unwrap_or_default(),
            channels(self.channel)
        )
    }
}

impl std::fmt::Display for Texture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let args: Vec<_> = self.texcoords.iter().map(|t| format!("var{t}")).collect();
        write!(
            f,
            "Texture({}, {}){}",
            self.name,
            args.join(", "),
            channels(self.channel)
        )
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Int(i) => write!(f, "{i:?}"),
            Value::Uint(u) => write!(f, "{u:?}"),
            Value::Float(c) => write!(f, "{:?}", c.to_float()),
            Value::Bool(b) => write!(f, "{b:?}"),
            Value::Parameter(p) => write!(f, "{p}"),
            Value::Texture(t) => write!(f, "{t}"),
            Value::Attribute(a) => write!(f, "{a}"),
        }
    }
}

fn channels(c: Option<char>) -> String {
    c.map(|c| format!(".{c}")).unwrap_or_default()
}

fn channels_xyz(c: Option<ChannelXyz>) -> String {
    c.map(|c| format!(".{c}")).unwrap_or_default()
}

/// Assignment information for the channels of each output.
/// This includes channels from textures, material parameters, or shader constants.
// TODO: index into scalar or vector exprs for arguments
#[cfg_attr(feature = "arbitrary", derive(arbitrary::Arbitrary))]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum OutputExprXyz {
    Value(ValueXyz),
    Func {
        op: OperationXyz,
        /// Index into XYZ [exprs_xyz](struct.ShaderProgram.html#structfield.exprs_xyz)
        /// for the function argument list `[arg0, arg1, ...]`.
        args: Vec<usize>,
        channel: Option<ChannelXyz>,
    },
}

#[cfg_attr(feature = "arbitrary", derive(arbitrary::Arbitrary))]
#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy, Display, FromRepr, Default)]
pub enum OperationXyz {
    /// An unsupported operation or function call.
    #[default]
    Unk,
    /// `mix(arg0.xyz, arg1.xyz, arg2.xyz)`
    Mix,
    /// `arg0.xyz * arg1.xyz`
    Mul,
    /// `arg0.xyz / arg1.xyz`
    Div,
    /// `arg0.xyz + arg1.xyz`
    Add,
    /// `arg0.xyz - arg1.xyz`
    Sub,
    /// `fma(arg0.xyz, arg1.xyz, arg2.xyz)` or `arg0.xyz * arg1.xyz + arg2.xyz`
    Fma,
    /// `mix(arg0.xyz, arg0.xyz * arg1.xyz, arg2.xyz)`
    MulRatio,
    /// `overlay(arg0.xyz, arg1.xyz)`.
    Overlay,
    /// `overlay2(arg0.xyz, arg1.xyz)`.
    Overlay2,
    /// `mix(arg0.xyz, overlay(arg0.xyz, arg1.xyz), arg2.xyz)`.
    OverlayRatio,
    /// `pow(arg0.xyz, arg1.xyz)`
    Power,
    /// `min(arg0.xyz, arg1.xyz)`
    Min,
    /// `max(arg0.xyz, arg1.xyz)`
    Max,
    /// `clamp(arg0.xyz, arg1.xyz, arg2.xyz)`
    Clamp,
    /// `abs(arg0.xyz)`
    Abs,
    /// `pow(vec3(1.0 - n_dot_v), arg0.xyz * 5.0)`
    Fresnel,
    /// `sqrt(arg0.xyz)`
    Sqrt,
    /// `reflect(arg0.xyz, arg1.xyz)`
    Reflect,
    /// `floor(arg0.xyz)`
    Floor,
    /// `if arg0.xyz { arg1.xyz } else { arg2.xyz }` or `select(arg2.xyz, arg1.xyz, arg0.xyz)`
    Select,
    /// `arg0.xyz == arg1.xyz`
    Equal,
    /// `arg0.xyz != arg1.xyz`
    NotEqual,
    /// `arg0.xyz < arg1.xyz`
    Less,
    /// `arg0.xyz > arg1.xyz`
    Greater,
    /// `arg0.xyz <= arg1.xyz`
    LessEqual,
    /// `arg0.xyz >= arg1.xyz`
    GreaterEqual,
    NormalMap,
    NormalMapIntensity,
    /// `monochrome(arg0.x, arg0.y, arg0.z, arg1.x)`
    Monochrome,
    /// `-arg0.xyz`
    Negate,
    /// `float(arg0.xyz)`
    Float,
    /// `int(arg0.xyz)`
    Int,
    /// `uint(arg0.xyz)`
    Uint,
    /// `trunc(arg0.xyz)`
    Truncate,
    /// `floatBitsToInt(arg0.xyz)`
    FloatBitsToInt,
    /// `floatBitsToUint(arg0.xyz)`
    FloatBitsToUint,
    /// `intBitsToFloat(arg0.xyz)`
    IntBitsToFloat,
    /// `uintBitsToFloat(arg0.xyz)`
    UintBitsToFloat,
    /// `inversesqrt(arg0.xyz)`
    InverseSqrt,
    /// `!arg0.xyz`
    Not,
    /// `arg0.xyz << arg1.xyz`
    LeftShift,
    /// `arg0.xyz >> arg1.xyz`
    RightShift,
    /// `exp2(arg0.xyz)`
    Exp2,
    /// `log2(arg0.xyz)`
    Log2,
    /// `sin(arg0.xyz)`
    Sin,
    /// `cos(arg0.xyz)`
    Cos,
    /// `normalize(arg0.xyz)`
    Normalize,
    // TODO: matmul operations?
    SkinVector,
    SkinPoint,
    ValInfIntensity,
}

#[cfg_attr(feature = "arbitrary", derive(arbitrary::Arbitrary))]
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ValueXyz {
    Texture(TextureXyz),
    Attribute(AttributeXyz),
    Parameter(ParameterXyz),
    Float([F32Bits; 3]),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TextureXyz {
    /// The name of the texture like `s0` or `gTResidentTex09`.
    pub name: SmolStr,
    /// Indices into scalar [assigmments](struct.OutputAssignments.html#structfield.assignments)
    /// for the texture coordinates.
    pub texcoords: Vec<usize>,
    pub channel: Option<ChannelXyz>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AttributeXyz {
    pub name: SmolStr,
    pub channel: Option<ChannelXyz>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ParameterXyz {
    pub name: SmolStr,
    pub field: SmolStr,
    // TODO: These should still be scalar indices?
    pub index: Option<usize>,
    pub index2: Option<usize>,
    pub channel: Option<ChannelXyz>,
}

#[cfg_attr(feature = "arbitrary", derive(arbitrary::Arbitrary))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChannelXyz {
    Xyz,
    X,
    Y,
    Z,
    W,
}

impl std::fmt::Display for OutputExprXyz {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OutputExprXyz::Value(d) => write!(f, "{d}"),
            OutputExprXyz::Func { op, args, channel } => {
                let args: Vec<_> = args.iter().map(|a| format!("var{a}")).collect();
                write!(f, "{op}({}){}", args.join(", "), channels_xyz(*channel))
            }
        }
    }
}

impl std::fmt::Display for ValueXyz {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ValueXyz::Float(c) => write!(f, "{:?}", c.map(|f| f.to_float())),
            ValueXyz::Parameter(p) => write!(f, "{p}"),
            ValueXyz::Texture(t) => write!(f, "{t}"),
            ValueXyz::Attribute(a) => write!(f, "{a}"),
        }
    }
}

impl std::fmt::Display for TextureXyz {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let args: Vec<_> = self.texcoords.iter().map(|t| format!("var{t}")).collect();
        write!(
            f,
            "Texture({}, {}){}",
            self.name,
            args.join(", "),
            channels_xyz(self.channel)
        )
    }
}

impl std::fmt::Display for AttributeXyz {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}{}", self.name, channels_xyz(self.channel))
    }
}

impl std::fmt::Display for ParameterXyz {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}{}{}{}{}",
            self.name,
            if self.field.is_empty() {
                String::new()
            } else {
                format!(".{}", self.field)
            },
            self.index.map(|i| format!("[var{i}]")).unwrap_or_default(),
            self.index2.map(|i| format!("[var{i}]")).unwrap_or_default(),
            channels_xyz(self.channel)
        )
    }
}

impl std::fmt::Display for ChannelXyz {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChannelXyz::Xyz => write!(f, "xyz"),
            ChannelXyz::X => write!(f, "xxx"),
            ChannelXyz::Y => write!(f, "yyy"),
            ChannelXyz::Z => write!(f, "zzz"),
            ChannelXyz::W => write!(f, "www"),
        }
    }
}

#[cfg(feature = "arbitrary")]
impl<'a> arbitrary::Arbitrary<'a> for Attribute {
    fn arbitrary(u: &mut arbitrary::Unstructured) -> arbitrary::Result<Self> {
        Ok(Self {
            name: crate::arbitrary_smolstr(u)?,
            channel: u.arbitrary()?,
        })
    }
}

#[cfg(feature = "arbitrary")]
impl<'a> arbitrary::Arbitrary<'a> for Parameter {
    fn arbitrary(u: &mut arbitrary::Unstructured) -> arbitrary::Result<Self> {
        Ok(Self {
            name: crate::arbitrary_smolstr(u)?,
            field: crate::arbitrary_smolstr(u)?,
            index: u.arbitrary()?,
            index2: u.arbitrary()?,
            channel: u.arbitrary()?,
        })
    }
}

#[cfg(feature = "arbitrary")]
impl<'a> arbitrary::Arbitrary<'a> for Texture {
    fn arbitrary(u: &mut arbitrary::Unstructured) -> arbitrary::Result<Self> {
        Ok(Self {
            name: crate::arbitrary_smolstr(u)?,
            texcoords: u.arbitrary()?,
            channel: u.arbitrary()?,
        })
    }
}

#[cfg(feature = "arbitrary")]
impl<'a> arbitrary::Arbitrary<'a> for TextureXyz {
    fn arbitrary(u: &mut arbitrary::Unstructured) -> arbitrary::Result<Self> {
        Ok(Self {
            name: crate::arbitrary_smolstr(u)?,
            channel: u.arbitrary()?,
            texcoords: u.arbitrary()?,
        })
    }
}

#[cfg(feature = "arbitrary")]
impl<'a> arbitrary::Arbitrary<'a> for AttributeXyz {
    fn arbitrary(u: &mut arbitrary::Unstructured) -> arbitrary::Result<Self> {
        Ok(Self {
            name: crate::arbitrary_smolstr(u)?,
            channel: u.arbitrary()?,
        })
    }
}

#[cfg(feature = "arbitrary")]
impl<'a> arbitrary::Arbitrary<'a> for ParameterXyz {
    fn arbitrary(u: &mut arbitrary::Unstructured) -> arbitrary::Result<Self> {
        Ok(Self {
            name: crate::arbitrary_smolstr(u)?,
            field: crate::arbitrary_smolstr(u)?,
            index: u.arbitrary()?,
            index2: u.arbitrary()?,
            channel: u.arbitrary()?,
        })
    }
}

#[cfg(feature = "arbitrary")]
impl<'a> arbitrary::Arbitrary<'a> for ShaderProgram {
    fn arbitrary(u: &mut arbitrary::Unstructured) -> arbitrary::Result<Self> {
        let output_dependencies: Vec<(String, usize)> = u.arbitrary()?;
        let output_dependencies_xyz: Vec<(String, usize)> = u.arbitrary()?;
        Ok(Self {
            output_dependencies: output_dependencies
                .into_iter()
                .map(|(k, v)| (k.into(), v))
                .collect(),
            outline_width: u.arbitrary()?,
            normal_intensity: u.arbitrary()?,
            exprs: u.arbitrary()?,
            output_dependencies_xyz: output_dependencies_xyz
                .into_iter()
                .map(|(k, v)| (k.into(), v))
                .collect(),
            exprs_xyz: u.arbitrary()?,
            val_inf_intensity: u.arbitrary()?,
            discard_condition: u.arbitrary()?,
        })
    }
}
