//! What a USD value type name says about its values, for an editor that
//! takes any of them.

/// What a value is made of, by how a hand would move it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueForm {
    /// `bool`.
    Flag,
    /// A whole number: `int`, `uint`, `int64`, `uint64`, `uchar`.
    Whole,
    /// A real number: `double`, `float`, `half`.
    Real,
    /// A `timecode`.
    Time,
    /// Two to four numbers side by side: `float3`, `texCoord2f`, `int2`.
    Vector,
    /// A place in space, of three numbers: `point3f`.
    Point,
    /// A direction in space, of three numbers: `normal3f`, `vector3d`.
    Direction,
    /// `color3f`, `color4f` and their kin.
    Colour,
    /// A rotation as a quaternion, its real part first: `quatf`.
    Quaternion,
    /// A square matrix, row by row: `matrix4d`, `frame4d`.
    Matrix,
    /// A `token`: a word, often one of a few.
    Token,
    /// A `string` or a `pathExpression`.
    Text,
    /// An `asset`: a file.
    Asset,
    /// Anything else, which holds nothing to edit (`opaque`, `group`).
    Other,
}

/// A value type name taken apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValueType {
    /// What one element is.
    pub form: ValueForm,
    /// Numbers in one element; 0 for text and the rest.
    pub stride: usize,
    /// Whether each number is whole.
    pub whole: bool,
    /// Whether the value is an array of such elements.
    pub array: bool,
}

impl ValueType {
    /// Reads a type name as Sdf spells it (`point3f[]`).
    pub fn parse(name: &str) -> ValueType {
        let (scalar, array) = match name.strip_suffix("[]") {
            Some(scalar) => (scalar, true),
            None => (name, false),
        };
        let (form, stride, whole) = Self::element(scalar);
        ValueType {
            form,
            stride,
            whole,
            array,
        }
    }

    fn element(name: &str) -> (ValueForm, usize, bool) {
        use ValueForm::*;
        match name {
            "bool" => return (Flag, 1, true),
            "uchar" | "int" | "uint" | "int64" | "uint64" => return (Whole, 1, true),
            "half" | "float" | "double" => return (Real, 1, false),
            "timecode" => return (Time, 1, false),
            "token" => return (Token, 0, false),
            "string" | "pathExpression" => return (Text, 0, false),
            "asset" => return (Asset, 0, false),
            "frame4d" => return (Matrix, 16, false),
            _ => {}
        }
        // A word, how many, and the precision: `texCoord2f`, `matrix4d`.
        let Some(at) = name.find(|c: char| c.is_ascii_digit()) else {
            return match name {
                "quath" | "quatf" | "quatd" => (Quaternion, 4, false),
                _ => (Other, 0, false),
            };
        };
        let count = usize::from(name.as_bytes()[at] - b'0');
        if !(2..=4).contains(&count) {
            return (Other, 0, false);
        }
        match &name[..at] {
            "int" => (Vector, count, true),
            "half" | "float" | "double" | "texCoord" => (Vector, count, false),
            "point" => (Point, count, false),
            "normal" | "vector" => (Direction, count, false),
            "color" => (Colour, count, false),
            "matrix" => (Matrix, count * count, false),
            _ => (Other, 0, false),
        }
    }

    /// Whether the value is numbers.
    pub fn numeric(&self) -> bool {
        self.stride > 0
    }

    /// Whether the value is text.
    pub fn text(&self) -> bool {
        matches!(
            self.form,
            ValueForm::Token | ValueForm::Text | ValueForm::Asset
        )
    }

    /// The type of one element.
    pub fn one(self) -> ValueType {
        ValueType {
            array: false,
            ..self
        }
    }
}

/// How an attribute's value is laid out at the scene's time
/// (`ovrig_value_info_t`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ValueInfo {
    /// Numbers in one element; 0 for a type that holds none.
    pub stride: u32,
    /// Elements, or entries of text; 0 with no value.
    pub length: u32,
    /// Whether the type is an array.
    pub array: bool,
    /// The least the attribute's limits metadata asks for.
    pub low: Option<f64>,
    /// The most.
    pub high: Option<f64>,
    /// The rig refuses a value past them.
    pub strict: bool,
}

impl ValueInfo {
    /// Holds what was typed or dragged to the range a rig is strict about;
    /// other limits may be gone past. No number is the lower end.
    pub fn hold(&self, values: &mut [f64]) {
        if let (true, Some(low), Some(high)) = (self.strict, self.low, self.high) {
            for value in values {
                *value = value.max(low).min(high);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sdf_type_name_says_how_it_is_edited() {
        use ValueForm::*;
        for (name, form, stride, whole) in [
            ("bool", Flag, 1, true),
            ("uchar", Whole, 1, true),
            ("int", Whole, 1, true),
            ("uint64", Whole, 1, true),
            ("half", Real, 1, false),
            ("double", Real, 1, false),
            ("timecode", Time, 1, false),
            ("int2", Vector, 2, true),
            ("half3", Vector, 3, false),
            ("double4", Vector, 4, false),
            ("texCoord2f", Vector, 2, false),
            ("texCoord3h", Vector, 3, false),
            ("point3f", Point, 3, false),
            ("normal3h", Direction, 3, false),
            ("vector3d", Direction, 3, false),
            ("color3f", Colour, 3, false),
            ("color4h", Colour, 4, false),
            ("quatf", Quaternion, 4, false),
            ("quath", Quaternion, 4, false),
            ("matrix2d", Matrix, 4, false),
            ("matrix3d", Matrix, 9, false),
            ("matrix4d", Matrix, 16, false),
            ("frame4d", Matrix, 16, false),
            ("token", Token, 0, false),
            ("string", Text, 0, false),
            ("pathExpression", Text, 0, false),
            ("asset", Asset, 0, false),
            ("opaque", Other, 0, false),
            ("group", Other, 0, false),
            ("rel", Other, 0, false),
        ] {
            let read = ValueType::parse(name);
            assert_eq!(
                (read.form, read.stride, read.whole, read.array),
                (form, stride, whole, false),
                "{name}"
            );
            let array = ValueType::parse(&format!("{name}[]"));
            assert!(array.array, "{name}[]");
            assert_eq!(array.one(), read, "{name}[]");
        }
    }
}
