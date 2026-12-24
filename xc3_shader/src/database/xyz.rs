use crate::expr::xyz::{OperationXyzChannel, XyzArg, XyzArgs};
use xc3_model::shader_database::{Operation, OperationXyz};

impl OperationXyzChannel for Operation {
    type OperationXyz = OperationXyz;

    fn operation_xyz_channel(&self) -> Option<(Self::OperationXyz, Option<char>)> {
        // TODO: Support more operations as vector operations?
        match *self {
            Operation::Unk => Some((OperationXyz::Unk, None)),
            Operation::Mix => Some((OperationXyz::Mix, None)),
            Operation::Mul => Some((OperationXyz::Mul, None)),
            Operation::Div => Some((OperationXyz::Div, None)),
            Operation::Add => Some((OperationXyz::Add, None)),
            Operation::Sub => Some((OperationXyz::Sub, None)),
            Operation::Fma => Some((OperationXyz::Fma, None)),
            Operation::MulRatio => Some((OperationXyz::MulRatio, None)),
            Operation::AddNormalX => None,
            Operation::AddNormalY => None,
            Operation::Overlay => Some((OperationXyz::Overlay, None)),
            Operation::Overlay2 => Some((OperationXyz::Overlay2, None)),
            Operation::OverlayRatio => Some((OperationXyz::OverlayRatio, None)),
            Operation::Power => Some((OperationXyz::Power, None)),
            Operation::Min => Some((OperationXyz::Min, None)),
            Operation::Max => Some((OperationXyz::Max, None)),
            Operation::Clamp => Some((OperationXyz::Clamp, None)),
            Operation::Abs => Some((OperationXyz::Abs, None)),
            Operation::Fresnel => Some((OperationXyz::Fresnel, None)),
            Operation::Sqrt => Some((OperationXyz::Sqrt, None)),
            Operation::TexMatrix => None,
            Operation::TexParallaxX => None,
            Operation::TexParallaxY => None,
            Operation::ReflectX => Some((OperationXyz::Reflect, Some('x'))),
            Operation::ReflectY => Some((OperationXyz::Reflect, Some('x'))),
            Operation::ReflectZ => Some((OperationXyz::Reflect, Some('x'))),
            Operation::Floor => Some((OperationXyz::Floor, None)),
            Operation::Select => Some((OperationXyz::Select, None)),
            Operation::Equal => Some((OperationXyz::Equal, None)),
            Operation::NotEqual => Some((OperationXyz::NotEqual, None)),
            Operation::Less => Some((OperationXyz::Less, None)),
            Operation::Greater => Some((OperationXyz::Greater, None)),
            Operation::LessEqual => Some((OperationXyz::LessEqual, None)),
            Operation::GreaterEqual => Some((OperationXyz::GreaterEqual, None)),
            Operation::Dot4 => None,
            Operation::NormalMapX => Some((OperationXyz::NormalMap, Some('x'))),
            Operation::NormalMapY => Some((OperationXyz::NormalMap, Some('y'))),
            Operation::NormalMapZ => Some((OperationXyz::NormalMap, Some('z'))),
            Operation::NormalMapIntensityX => Some((OperationXyz::NormalMapIntensity, Some('x'))),
            Operation::NormalMapIntensityY => Some((OperationXyz::NormalMapIntensity, Some('y'))),
            Operation::NormalMapIntensityZ => Some((OperationXyz::NormalMapIntensity, Some('z'))),
            Operation::MonochromeX => Some((OperationXyz::Monochrome, Some('x'))),
            Operation::MonochromeY => Some((OperationXyz::Monochrome, Some('y'))),
            Operation::MonochromeZ => Some((OperationXyz::Monochrome, Some('z'))),
            Operation::Negate => Some((OperationXyz::Negate, None)),
            Operation::FurInstanceAlpha => None,
            Operation::Float => Some((OperationXyz::Float, None)),
            Operation::Int => Some((OperationXyz::Int, None)),
            Operation::Uint => Some((OperationXyz::Uint, None)),
            Operation::Truncate => Some((OperationXyz::Truncate, None)),
            Operation::FloatBitsToInt => Some((OperationXyz::FloatBitsToInt, None)),
            Operation::FloatBitsToUint => Some((OperationXyz::FloatBitsToUint, None)),
            Operation::IntBitsToFloat => Some((OperationXyz::IntBitsToFloat, None)),
            Operation::UintBitsToFloat => Some((OperationXyz::UintBitsToFloat, None)),
            Operation::InverseSqrt => Some((OperationXyz::InverseSqrt, None)),
            Operation::Not => Some((OperationXyz::Not, None)),
            Operation::LeftShift => Some((OperationXyz::LeftShift, None)),
            Operation::RightShift => Some((OperationXyz::RightShift, None)),
            Operation::And => None,
            Operation::Or => None,
            Operation::BitAnd => None,
            Operation::BitOr => None,
            Operation::BitXor => None,
            Operation::PartialDerivativeX => None,
            Operation::PartialDerivativeY => None,
            Operation::Exp2 => Some((OperationXyz::Exp2, None)),
            Operation::Log2 => Some((OperationXyz::Log2, None)),
            Operation::Sin => Some((OperationXyz::Sin, None)),
            Operation::Cos => Some((OperationXyz::Cos, None)),
            Operation::NormalizeX => Some((OperationXyz::Normalize, Some('x'))),
            Operation::NormalizeZ => Some((OperationXyz::Normalize, Some('y'))),
            Operation::NormalizeY => Some((OperationXyz::Normalize, Some('z'))),
            // TODO: Support xyz ops for transforms?
            Operation::MatMulPointProjX => None,
            Operation::MatMulPointProjY => None,
            Operation::MatMulPointProjZ => None,
            Operation::MatMulPointProjW => None,
            Operation::MatMulPointInstanceX => None,
            Operation::MatMulPointInstanceY => None,
            Operation::MatMulPointInstanceZ => None,
            Operation::MatMulVectorInstanceX => None,
            Operation::MatMulVectorInstanceY => None,
            Operation::MatMulVectorInstanceZ => None,
            Operation::SkinVectorX => Some((OperationXyz::SkinVector, Some('x'))),
            Operation::SkinVectorY => Some((OperationXyz::SkinVector, Some('y'))),
            Operation::SkinVectorZ => Some((OperationXyz::SkinVector, Some('z'))),
            Operation::SkinPointX => Some((OperationXyz::SkinPoint, Some('x'))),
            Operation::SkinPointY => Some((OperationXyz::SkinPoint, Some('y'))),
            Operation::SkinPointZ => Some((OperationXyz::SkinPoint, Some('z'))),
            Operation::IsNaN => None,
            // TODO: Combined xyz operation?
            Operation::ValInfIntensityX => Some((OperationXyz::ValInfIntensity, Some('x'))),
            Operation::ValInfIntensityY => Some((OperationXyz::ValInfIntensity, Some('y'))),
            Operation::ValInfIntensityZ => Some((OperationXyz::ValInfIntensity, Some('z'))),
        }
    }
}

impl XyzArgs for OperationXyz {
    fn xyz_args(&self) -> Option<Vec<XyzArg>> {
        match self {
            OperationXyz::Reflect => Some(vec![XyzArg::Merged]),
            OperationXyz::Monochrome => Some(vec![XyzArg::Merged, XyzArg::Separate]),
            OperationXyz::Normalize => Some(vec![XyzArg::Merged]),
            OperationXyz::SkinVector => Some(vec![XyzArg::Merged]),
            OperationXyz::SkinPoint => Some(vec![XyzArg::Merged]),
            OperationXyz::ValInfIntensity => Some(vec![XyzArg::Merged, XyzArg::Separate]),
            // Use XyzArg::Separate for all args
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::expr::{
        Attribute, OutputExpr, Texture, Value,
        xyz::{
            AttributeXyz, ChannelXyz, ExprCacheXyz, OutputExprXyz, TextureXyz, ValueXyz,
            merge_xyz_exprs,
        },
    };

    fn merge_xyz(
        x: usize,
        y: usize,
        z: usize,
        exprs: &[OutputExpr<Operation>],
    ) -> Option<(usize, Vec<OutputExprXyz<OperationXyz>>)> {
        let mut exprs_xyz = ExprCacheXyz::default();
        let index = merge_xyz_exprs(x, y, z, exprs, &mut exprs_xyz)?;
        Some((index, exprs_xyz.into_exprs()))
    }

    #[test]
    fn merge_xyz_empty() {
        assert_eq!(None, merge_xyz(0, 0, 0, &[]));
    }

    #[test]
    fn merge_xyz_invalid_channels() {
        let assignments = [
            OutputExpr::Value(Value::Float(0.0.into())),
            OutputExpr::Value(Value::Texture(Texture {
                name: "s0".into(),
                texcoords: vec![0, 0],
                level: None,
                channel: Some('z'),
            })),
            OutputExpr::Value(Value::Texture(Texture {
                name: "s0".into(),
                texcoords: vec![0, 0],
                level: None,
                channel: Some('y'),
            })),
            OutputExpr::Value(Value::Texture(Texture {
                name: "s0".into(),
                texcoords: vec![0, 0],
                level: None,
                channel: Some('x'),
            })),
        ];
        assert_eq!(None, merge_xyz(1, 2, 3, &assignments));
    }

    #[test]
    fn merge_xyz_single_channel() {
        let assignments = [
            OutputExpr::Value(Value::Float(0.0.into())),
            OutputExpr::Value(Value::Texture(Texture {
                name: "s0".into(),
                texcoords: vec![0, 0],
                level: None,
                channel: Some('w'),
            })),
        ];
        assert_eq!(
            Some((
                0,
                vec![OutputExprXyz::Value(ValueXyz::Texture(TextureXyz {
                    name: "s0".into(),
                    channel: Some(ChannelXyz::W),
                    texcoords: vec![0, 0]
                }))]
            )),
            merge_xyz(1, 1, 1, &assignments)
        );
    }

    #[test]
    fn merge_xyz_multiple_channels() {
        let assignments = [
            OutputExpr::Value(Value::Float(0.0.into())),
            OutputExpr::Value(Value::Texture(Texture {
                name: "s0".into(),
                texcoords: vec![0, 0],
                level: None,
                channel: Some('x'),
            })),
            OutputExpr::Value(Value::Float(1.0.into())),
            OutputExpr::Value(Value::Attribute(Attribute {
                name: "vColor".into(),
                channel: Some('x'),
            })),
            OutputExpr::Value(Value::Texture(Texture {
                name: "s0".into(),
                texcoords: vec![0, 0],
                level: None,
                channel: Some('y'),
            })),
            OutputExpr::Value(Value::Float(2.0.into())),
            OutputExpr::Value(Value::Attribute(Attribute {
                name: "vColor".into(),
                channel: Some('y'),
            })),
            OutputExpr::Value(Value::Texture(Texture {
                name: "s0".into(),
                texcoords: vec![0, 0],
                level: None,
                channel: Some('z'),
            })),
            OutputExpr::Value(Value::Float(3.0.into())),
            OutputExpr::Value(Value::Attribute(Attribute {
                name: "vColor".into(),
                channel: Some('z'),
            })),
            OutputExpr::Func {
                op: Operation::Fma,
                args: vec![1, 2, 3],
            },
            OutputExpr::Func {
                op: Operation::Fma,
                args: vec![4, 5, 6],
            },
            OutputExpr::Func {
                op: Operation::Fma,
                args: vec![7, 8, 9],
            },
        ];
        assert_eq!(
            Some((
                3,
                vec![
                    OutputExprXyz::Value(ValueXyz::Texture(TextureXyz {
                        name: "s0".into(),
                        channel: Some(ChannelXyz::Xyz),
                        texcoords: vec![0, 0]
                    })),
                    OutputExprXyz::Value(ValueXyz::Float([1.0.into(), 2.0.into(), 3.0.into()])),
                    OutputExprXyz::Value(ValueXyz::Attribute(AttributeXyz {
                        name: "vColor".into(),
                        channel: Some(ChannelXyz::Xyz)
                    })),
                    OutputExprXyz::Func {
                        op: OperationXyz::Fma,
                        args: vec![0, 1, 2],
                        channel: None
                    }
                ]
            )),
            merge_xyz(10, 11, 12, &assignments)
        );
    }
}
