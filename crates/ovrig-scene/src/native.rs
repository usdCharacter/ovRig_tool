//! The scene over `ovrigScene`. Built with the `native` feature, which needs
//! the C++ tree built with OpenUSD.
#![allow(unsafe_code)]

use crate::recall::{asked, Answer, Memo};
use crate::{PictureJob, PosePacket, Scene, Sculpt, ShapesCopy, TakenBack, Trial};
use ovrig_core::{Command, Transaction};
use ovrig_sys as sys;
use ovrig_types::math::{self, Avars, RotationOrder};
use ovrig_types::{
    AnimBlend, AnimLayer, AnimLayerEdit, ArcArm, ArcKind, BadRig, Brush, BrushDistance,
    BrushSample, Change, ChangeKind, Channel, ChannelKind, ChannelType, CompositionArc,
    ControlFrame, CurveEdit, CurveInfo, CurveSource, Deformer, Error, ExecKind, ExecOp,
    Extrapolation, EyeShape, FileLayer, FiringShape, FrameState, GuideLine, Interp, Key, KeySide,
    LayerInfo, LayerText, Limb, MapSource, Material, Matrix4, MeshHit, MeshMaterials, MeshTopology,
    MoverInfo, OperatorCaps, OperatorType, Opinion, OpinionKind, PathId, Picker, PickerButton,
    PickerButtonKind, PickerPanel, Picture, PictureFile, Pose, PoseGoal, PoseInterpolator,
    PoseReader, PoseType, PrimInfo, Primvar, ProfileOp, ProfileReport, ProfileScope, PropertyInfo,
    Result, Rgba, RigFault, RigRole, RootAssets, SculptChange, SculptHit, SculptInfo, SculptMirror,
    SculptNews, SculptPose, SculptResult, SculptStroke, SculptTarget, Shape, ShapeDeltas,
    ShapeEdit, ShapeItem, ShapeResult, ShapeSample, SkinClip, SkinEdit, SkinItem, SkinLayout,
    SkinResult, SkinRows, SkinShare, SpaceSwitch, StackArc, StackOpinion, Status, StrokeRows,
    Subset, SubsetEdit, SubsetElement, SurfaceReach, Tangent, TextError, TextLayer, TimeRange,
    TouchFace, TouchHit, TouchMesh, TouchRegion, ValueInfo, ValueSource, Vec2, WeightEdit,
    WeightKind, WeightNode, Wrap, ABI_VERSION,
};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

fn last_error(context: &str) -> String {
    // SAFETY: the library returns a view of a thread-local string that stays
    // valid until the next call on this thread; it is copied at once.
    let message = unsafe { sys::ovrig_scene_last_error().to_string_lossy() };
    format!("{context}: {message}")
}

/// `ovrig_scene_end_process`.
pub fn end_process(code: u8) {
    // SAFETY: takes a number, and does not return to anything that is gone.
    unsafe { sys::ovrig_scene_end_process(code.into()) }
}

fn check(raw: i32, context: &str) -> Result<()> {
    match Status::from_raw(raw) {
        Status::Ok => Ok(()),
        status => Err(Error::new(status, last_error(context))),
    }
}

fn count(len: usize, context: &str) -> Result<u32> {
    u32::try_from(len).map_err(|_| {
        Error::new(
            Status::InvalidArgument,
            format!("{context}: too many values"),
        )
    })
}

fn rotation_order(raw: u32) -> RotationOrder {
    RotationOrder::ALL
        .get(raw as usize)
        .copied()
        .unwrap_or_default()
}

/// Calls a "fill ids, report the total" entry point, growing the buffer
/// until everything fits. An error reads as none.
fn ids(call: impl FnMut(*mut u64, u32, *mut u32) -> sys::ovrig_status_t) -> Vec<PathId> {
    filled(0u64, call)
        .unwrap_or_default()
        .into_iter()
        .map(PathId)
        .collect()
}

/// Calls a count-and-fill entry point until its buffer holds every item.
/// `None` when the call fails.
fn filled<T: Clone>(
    empty: T,
    mut call: impl FnMut(*mut T, u32, *mut u32) -> sys::ovrig_status_t,
) -> Option<Vec<T>> {
    let mut buffer = vec![empty.clone(); 64];
    loop {
        let capacity = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        let mut total = 0;
        if call(buffer.as_mut_ptr(), capacity, &mut total) != 0 {
            return None;
        }
        if total <= capacity {
            buffer.truncate(total as usize);
            return Some(buffer);
        }
        buffer.resize(total as usize, empty.clone());
    }
}

/// A material's picture as the scene lists it.
fn map_source(raw: &sys::ovrig_map_t) -> Option<MapSource> {
    // SAFETY: the scene's texts, which stay until it lists materials again.
    let (file, st) = unsafe { (raw.file.to_string_lossy(), raw.st.to_string_lossy()) };
    let wrap = |of: u32| match of {
        1 => Wrap::Edge,
        2 => Wrap::Again,
        3 => Wrap::Mirrored,
        _ => Wrap::Nothing,
    };
    (!file.is_empty()).then(|| MapSource {
        picture: PictureFile {
            file,
            space: raw.space,
        },
        st,
        channel: u8::try_from(raw.channel)
            .ok()
            .filter(|channel| *channel < 4),
        wrap: raw.wrap.map(wrap),
        scale: raw.scale,
        bias: raw.bias,
        place: raw.place,
    })
}

/// Reads a picture, on any thread.
fn read_picture(file: &PictureFile, most: usize) -> Option<Picture> {
    let mut raw = std::ptr::null_mut();
    let name = sys::ovrig_str_t::borrowed(&file.file);
    let largest = u32::try_from(most).unwrap_or(u32::MAX);
    // SAFETY: name and raw outlive the call.
    let status = unsafe { sys::ovrig_picture_read(name, file.space, largest, &mut raw) };
    if status != 0 || raw.is_null() {
        return None;
    }
    let (mut texels, mut width, mut height, mut srgb) = (std::ptr::null(), 0, 0, false);
    // SAFETY: a picture just read; what is written outlives the call.
    let status =
        unsafe { sys::ovrig_picture_texels(raw, &mut texels, &mut width, &mut height, &mut srgb) };
    let (width, height) = (width as usize, height as usize);
    let copied = (status == 0 && !texels.is_null()).then(|| {
        // SAFETY: four bytes a texel until the picture is freed below.
        let bytes = unsafe { std::slice::from_raw_parts(texels, width * height * 4) };
        bytes.as_chunks::<4>().0.to_vec()
    });
    // SAFETY: read above, and nothing of it is used after.
    unsafe { sys::ovrig_picture_free(raw) };
    Picture::new(width, height, copied?, srgb, most)
}

/// Copies a borrowed packet out.
fn copy_packet(packet: &sys::ovrig_pose_packet_t) -> PosePacket {
    let n = packet.xform_count as usize;
    let mut xforms = Vec::with_capacity(n);
    if n > 0 && !packet.xform_prims.is_null() && !packet.xform_matrices.is_null() {
        // SAFETY: the packet's arrays hold xform_count entries (16
        // doubles each) until the release below.
        let (prims, matrices) = unsafe {
            (
                std::slice::from_raw_parts(packet.xform_prims, n),
                std::slice::from_raw_parts(packet.xform_matrices, n * 16),
            )
        };
        for (i, prim) in prims.iter().enumerate() {
            let mut m = [0.0; 16];
            m.copy_from_slice(&matrices[i * 16..i * 16 + 16]);
            xforms.push((PathId(*prim), m));
        }
    }
    let mut points = Vec::new();
    if packet.points_count > 0 && !packet.points.is_null() {
        // SAFETY: points_count spans, each with point_count xyz triples,
        // until the release below.
        let spans =
            unsafe { std::slice::from_raw_parts(packet.points, packet.points_count as usize) };
        for span in spans {
            let values = if span.points.is_null() {
                Vec::new()
            } else {
                // SAFETY: as above.
                unsafe { std::slice::from_raw_parts(span.points, span.point_count as usize * 3) }
                    .to_vec()
            };
            points.push((PathId(span.prim), values));
        }
    }
    let mut primvars = Vec::new();
    if packet.primvar_count > 0 && !packet.primvars.is_null() {
        // SAFETY: primvar_count spans, each naming `size` bytes and
        // value_count * components floats, until the release below.
        let spans =
            unsafe { std::slice::from_raw_parts(packet.primvars, packet.primvar_count as usize) };
        for span in spans {
            if span.name.data.is_null() || span.values.is_null() {
                continue;
            }
            // SAFETY: as above.
            let (name, values) = unsafe {
                (
                    std::slice::from_raw_parts(span.name.data.cast::<u8>(), span.name.size),
                    std::slice::from_raw_parts(
                        span.values,
                        span.value_count as usize * span.components as usize,
                    ),
                )
            };
            primvars.push(Primvar {
                prim: PathId(span.prim),
                name: String::from_utf8_lossy(name).into_owned(),
                components: span.components,
                values: values.to_vec(),
            });
        }
    }
    PosePacket {
        generation: packet.generation,
        time: packet.time,
        xforms,
        points,
        primvars,
    }
}

fn limb(raw: &sys::ovrig_limb_t) -> Limb {
    Limb {
        match_prim: PathId(raw.match_),
        rig_root: PathId(raw.rig_root),
        switch_control: PathId(raw.switch_control),
        switch_attribute: PathId(raw.switch_attribute),
        ik_value: raw.ik_value,
        joints: raw.joints.map(PathId),
        fk_controls: raw.fk_controls.map(PathId),
        ik_control: PathId(raw.ik_control),
        effector: PathId(raw.effector),
        pole: PathId(raw.pole),
        ik_channels: raw.ik_channels.map(PathId),
        fk_channels: raw.fk_channels.map(PathId),
        pin: PathId(raw.pin),
        twist: PathId(raw.twist),
    }
}

fn opinion_kind(kind: OpinionKind) -> sys::ovrig_opinion_kind_t {
    match kind {
        OpinionKind::Metadata => sys::OVRIG_OPINION_METADATA,
        OpinionKind::Attribute => sys::OVRIG_OPINION_ATTRIBUTE,
        OpinionKind::Connection => sys::OVRIG_OPINION_CONNECTION,
        OpinionKind::Relationship => sys::OVRIG_OPINION_RELATIONSHIP,
    }
}

fn deformer(raw: &sys::ovrig_deformer_t) -> Deformer {
    Deformer {
        mover: PathId(raw.mover),
        mesh: PathId(raw.mesh),
        // SAFETY: the view stays valid until the next call into the scene;
        // it is copied here.
        type_name: unsafe { raw.type_name.to_string_lossy() },
        enabled: raw.enabled,
        toggled: raw.toggled,
        weight: PathId(raw.weight),
        ordinal: raw.ordinal,
    }
}

fn extrapolation(raw: sys::ovrig_extrapolation_t) -> Extrapolation {
    match raw {
        sys::OVRIG_EXTRAP_CONSTANT => Extrapolation::Constant,
        sys::OVRIG_EXTRAP_LINEAR => Extrapolation::Linear,
        sys::OVRIG_EXTRAP_CYCLE => Extrapolation::Cycle,
        sys::OVRIG_EXTRAP_CYCLE_OFFSET => Extrapolation::CycleOffset,
        sys::OVRIG_EXTRAP_OSCILLATE => Extrapolation::Oscillate,
        _ => Extrapolation::Other,
    }
}

fn raw_extrapolation(mode: Option<Extrapolation>) -> sys::ovrig_extrapolation_t {
    match mode {
        Some(Extrapolation::Constant) => sys::OVRIG_EXTRAP_CONSTANT,
        Some(Extrapolation::Linear) => sys::OVRIG_EXTRAP_LINEAR,
        Some(Extrapolation::Cycle) => sys::OVRIG_EXTRAP_CYCLE,
        Some(Extrapolation::CycleOffset) => sys::OVRIG_EXTRAP_CYCLE_OFFSET,
        Some(Extrapolation::Oscillate) => sys::OVRIG_EXTRAP_OSCILLATE,
        Some(Extrapolation::Other) | None => sys::OVRIG_EXTRAP_OTHER,
    }
}

fn interp(raw: sys::ovrig_interp_t) -> Interp {
    match raw {
        sys::OVRIG_INTERP_HELD => Interp::Held,
        sys::OVRIG_INTERP_LINEAR => Interp::Linear,
        sys::OVRIG_INTERP_CURVE => Interp::Curve,
        _ => Interp::Block,
    }
}

fn raw_tangent(tangent: Tangent) -> sys::ovrig_tangent_t {
    match tangent {
        Tangent::Auto => sys::OVRIG_TANGENT_AUTO,
        Tangent::Spline => sys::OVRIG_TANGENT_SPLINE,
        Tangent::Linear => sys::OVRIG_TANGENT_LINEAR,
        Tangent::Flat => sys::OVRIG_TANGENT_FLAT,
        Tangent::Step => sys::OVRIG_TANGENT_STEP,
    }
}

fn raw_side(side: KeySide) -> sys::ovrig_key_side_t {
    match side {
        KeySide::Both => sys::OVRIG_SIDE_BOTH,
        KeySide::In => sys::OVRIG_SIDE_IN,
        KeySide::Out => sys::OVRIG_SIDE_OUT,
    }
}

fn raw_interp(interp: Interp) -> sys::ovrig_interp_t {
    match interp {
        Interp::Held => sys::OVRIG_INTERP_HELD,
        Interp::Linear => sys::OVRIG_INTERP_LINEAR,
        Interp::Curve => sys::OVRIG_INTERP_CURVE,
        Interp::Block => sys::OVRIG_INTERP_BLOCK,
    }
}

fn key_from(raw: &sys::ovrig_key_t) -> Key {
    Key {
        time: raw.time,
        value: raw.value,
        pre_value: raw.pre_value,
        pre_slope: raw.pre_slope,
        post_slope: raw.post_slope,
        pre_width: raw.pre_width,
        post_width: raw.post_width,
        next_interp: interp(raw.next_interp),
        dual: raw.dual != 0,
        pre_auto: raw.pre_auto != 0,
        post_auto: raw.post_auto != 0,
        broken: raw.broken != 0,
    }
}

fn raw_key(key: &Key) -> sys::ovrig_key_t {
    sys::ovrig_key_t {
        time: key.time,
        value: key.value,
        pre_value: key.pre_value,
        pre_slope: key.pre_slope,
        post_slope: key.post_slope,
        pre_width: key.pre_width,
        post_width: key.post_width,
        next_interp: raw_interp(key.next_interp),
        dual: u8::from(key.dual),
        pre_auto: u8::from(key.pre_auto),
        post_auto: u8::from(key.post_auto),
        broken: u8::from(key.broken),
    }
}

/// A curve edit as the C op, with the arrays it points into.
struct RawCurveOp<'a> {
    op: sys::ovrig_curve_op_t,
    times: &'a [f64],
    keys: Vec<sys::ovrig_key_t>,
}

impl RawCurveOp<'_> {
    /// The op, pointing at its times and keys; they live as long as `self`.
    fn wired(&mut self, context: &str) -> Result<&sys::ovrig_curve_op_t> {
        self.op.time_count = count(self.times.len(), context)?;
        self.op.times = self.times.as_ptr();
        self.op.key_count = count(self.keys.len(), context)?;
        self.op.keys = self.keys.as_ptr();
        Ok(&self.op)
    }
}

fn raw_curve_op(edit: &CurveEdit) -> RawCurveOp<'_> {
    let mut op = sys::ovrig_curve_op_t::default();
    let mut keys = Vec::new();
    let times: &[f64] = match edit {
        CurveEdit::SetTangent {
            times,
            side,
            slope,
            width,
        } => {
            op.kind = sys::OVRIG_CURVE_SET_TANGENT;
            op.side = raw_side(*side);
            op.value = *slope;
            op.width = width.unwrap_or(f64::NAN);
            times
        }
        CurveEdit::SetPreValue { times, value } => {
            op.kind = sys::OVRIG_CURVE_SET_PRE_VALUE;
            op.value = *value;
            times
        }
        CurveEdit::Single { times } => {
            op.kind = sys::OVRIG_CURVE_SINGLE;
            times
        }
        CurveEdit::CurveType { hermite } => {
            op.kind = sys::OVRIG_CURVE_SET_TYPE;
            op.hermite = u8::from(*hermite);
            &[]
        }
        CurveEdit::MovePre {
            times,
            dt,
            dv,
            snap,
        } => {
            op.kind = sys::OVRIG_CURVE_MOVE_PRE;
            op.dt = *dt;
            op.dv = *dv;
            op.snap = u8::from(*snap);
            times
        }
        CurveEdit::Replace {
            keys: new,
            pre,
            post,
        } => {
            op.kind = sys::OVRIG_CURVE_REPLACE;
            op.pre_extrapolation = raw_extrapolation(*pre);
            op.post_extrapolation = raw_extrapolation(*post);
            keys = new.iter().map(raw_key).collect();
            &[]
        }
        CurveEdit::MoveKeys {
            times,
            dt,
            dv,
            snap,
        } => {
            op.kind = sys::OVRIG_CURVE_MOVE_KEYS;
            op.dt = *dt;
            op.dv = *dv;
            op.snap = u8::from(*snap);
            times
        }
        CurveEdit::SetValue { times, value } => {
            op.kind = sys::OVRIG_CURVE_SET_VALUE;
            op.value = *value;
            times
        }
        CurveEdit::InsertKey { time } => {
            op.kind = sys::OVRIG_CURVE_INSERT_KEY;
            op.time = *time;
            &[]
        }
        CurveEdit::DeleteKeys { times } => {
            op.kind = sys::OVRIG_CURVE_DELETE_KEYS;
            times
        }
        CurveEdit::Tangents {
            times,
            tangent,
            side,
        } => {
            op.kind = sys::OVRIG_CURVE_TANGENTS;
            op.tangent = raw_tangent(*tangent);
            op.side = raw_side(*side);
            times
        }
        CurveEdit::Break { times } => {
            op.kind = sys::OVRIG_CURVE_BREAK;
            times
        }
        CurveEdit::Unify { times } => {
            op.kind = sys::OVRIG_CURVE_UNIFY;
            times
        }
        CurveEdit::Extrapolate { pre, post } => {
            op.kind = sys::OVRIG_CURVE_EXTRAPOLATE;
            op.pre_extrapolation = raw_extrapolation(*pre);
            op.post_extrapolation = raw_extrapolation(*post);
            &[]
        }
    };
    RawCurveOp { op, times, keys }
}

fn arc_kind(kind: ArcKind) -> sys::ovrig_arc_kind_t {
    match kind {
        ArcKind::Reference => sys::OVRIG_ARC_REFERENCE,
        ArcKind::Payload => sys::OVRIG_ARC_PAYLOAD,
        ArcKind::Inherit => sys::OVRIG_ARC_INHERIT,
        ArcKind::Specialize => sys::OVRIG_ARC_SPECIALIZE,
        ArcKind::VariantSet => sys::OVRIG_ARC_VARIANT_SET,
    }
}

fn arc_arm(arm: ArcArm) -> sys::ovrig_arc_arm_t {
    match arm {
        ArcArm::Explicit => sys::OVRIG_ARC_EXPLICIT,
        ArcArm::Prepend => sys::OVRIG_ARC_PREPEND,
        ArcArm::Append => sys::OVRIG_ARC_APPEND,
        ArcArm::Delete => sys::OVRIG_ARC_DELETE,
    }
}

fn channel(raw: &sys::ovrig_channel_t) -> Channel {
    Channel {
        attribute: PathId(raw.attribute),
        // SAFETY: the views stay valid until the next call into the scene;
        // they are copied here.
        name: unsafe { raw.name.to_string_lossy() },
        unit: unsafe { raw.unit.to_string_lossy() },
        kind: match raw.kind {
            sys::OVRIG_CHANNEL_TRANSLATE => ChannelKind::Translate,
            sys::OVRIG_CHANNEL_ROTATE => ChannelKind::Rotate,
            sys::OVRIG_CHANNEL_SCALE => ChannelKind::Scale,
            sys::OVRIG_CHANNEL_OTHER => ChannelKind::Other,
            _ => ChannelKind::Custom,
        },
        value_type: match raw.type_ {
            sys::OVRIG_CHANNEL_FLOAT => ChannelType::Float,
            sys::OVRIG_CHANNEL_INT => ChannelType::Int,
            sys::OVRIG_CHANNEL_BOOL => ChannelType::Bool,
            sys::OVRIG_CHANNEL_TOKEN => ChannelType::Token,
            sys::OVRIG_CHANNEL_STRING => ChannelType::Text,
            _ => ChannelType::Unsupported,
        },
        editable: raw.editable,
        driven: raw.driven,
        config: raw.config,
        animated: raw.animated,
        limited: raw.limited,
        minimum: raw.minimum,
        maximum: raw.maximum,
        fallback: raw.fallback,
    }
}

fn arc(raw: &sys::ovrig_arc_t) -> CompositionArc {
    CompositionArc {
        layer: raw.layer as usize,
        // SAFETY: the views stay valid until the next call into the scene;
        // they are copied here.
        layer_name: unsafe { raw.layer_name.to_string_lossy() },
        kind: match raw.kind {
            sys::OVRIG_ARC_PAYLOAD => ArcKind::Payload,
            sys::OVRIG_ARC_INHERIT => ArcKind::Inherit,
            sys::OVRIG_ARC_SPECIALIZE => ArcKind::Specialize,
            sys::OVRIG_ARC_VARIANT_SET => ArcKind::VariantSet,
            _ => ArcKind::Reference,
        },
        arm: match raw.arm {
            sys::OVRIG_ARC_EXPLICIT => ArcArm::Explicit,
            sys::OVRIG_ARC_APPEND => ArcArm::Append,
            sys::OVRIG_ARC_DELETE => ArcArm::Delete,
            _ => ArcArm::Prepend,
        },
        index: raw.index as usize,
        // SAFETY: as above.
        asset: unsafe { raw.asset.to_string_lossy() },
        target: unsafe { raw.target.to_string_lossy() },
        selection: unsafe { raw.selection.to_string_lossy() },
        offset: raw.offset,
        scale: raw.scale,
    }
}

fn prim_info(raw: &sys::ovrig_prim_info_t) -> PrimInfo {
    PrimInfo {
        path: PathId(raw.path),
        // SAFETY: the views stay valid until the next call into the scene;
        // they are copied here.
        name: unsafe { raw.name.to_string_lossy() },
        type_name: unsafe { raw.type_name.to_string_lossy() },
        kind: unsafe { raw.kind.to_string_lossy() },
        children: raw.child_count,
        active: raw.active,
        defined: raw.defined,
        instance: raw.instance,
        arcs: raw.arcs,
        rig: raw.rig,
    }
}

fn property_info(raw: &sys::ovrig_property_info_t) -> PropertyInfo {
    PropertyInfo {
        path: PathId(raw.path),
        // SAFETY: as in prim_info.
        name: unsafe { raw.name.to_string_lossy() },
        type_name: unsafe { raw.type_name.to_string_lossy() },
        value: unsafe { raw.value.to_string_lossy() },
        source: match raw.source {
            sys::OVRIG_VALUE_FALLBACK => ValueSource::Fallback,
            sys::OVRIG_VALUE_DEFAULT => ValueSource::Default,
            sys::OVRIG_VALUE_SAMPLES => ValueSource::Samples,
            sys::OVRIG_VALUE_SPLINE => ValueSource::Spline,
            sys::OVRIG_VALUE_CLIPS => ValueSource::Clips,
            _ => ValueSource::None,
        },
        relationship: raw.relationship,
        custom: raw.custom,
        authored: raw.authored,
        links: raw.link_count,
        components: raw.components,
    }
}

fn opinion(raw: &sys::ovrig_opinion_t) -> Opinion {
    Opinion {
        layer: (raw.layer != u32::MAX).then_some(raw.layer as usize),
        // SAFETY: the views stay valid until the next call into the scene;
        // they are copied here.
        layer_name: unsafe { raw.layer_name.to_string_lossy() },
        kind: match raw.kind {
            sys::OVRIG_OPINION_ATTRIBUTE => OpinionKind::Attribute,
            sys::OVRIG_OPINION_CONNECTION => OpinionKind::Connection,
            sys::OVRIG_OPINION_RELATIONSHIP => OpinionKind::Relationship,
            _ => OpinionKind::Metadata,
        },
        key: unsafe { raw.key.to_string_lossy() },
        value: unsafe { raw.value.to_string_lossy() },
        samples: raw.samples,
        winning: raw.winning,
    }
}

fn stack_opinion(raw: &sys::ovrig_stack_opinion_t) -> StackOpinion {
    // SAFETY: the views stay valid until the next call into the scene;
    // they are copied here.
    let text = |view: &sys::ovrig_str_t| unsafe { view.to_string_lossy() };
    StackOpinion {
        kind: match raw.kind {
            sys::OVRIG_OPINION_ATTRIBUTE => OpinionKind::Attribute,
            sys::OVRIG_OPINION_CONNECTION => OpinionKind::Connection,
            sys::OVRIG_OPINION_RELATIONSHIP => OpinionKind::Relationship,
            _ => OpinionKind::Metadata,
        },
        key: text(&raw.key),
        layer: (raw.layer != u32::MAX).then_some(raw.layer as usize),
        layer_name: text(&raw.layer_name),
        layer_identifier: text(&raw.layer_identifier),
        spec_path: text(&raw.spec_path),
        arc: match raw.arc {
            1 => StackArc::Reference,
            2 => StackArc::Payload,
            3 => StackArc::Inherit,
            4 => StackArc::Specialize,
            5 => StackArc::Variant,
            6 => StackArc::Relocate,
            7 => StackArc::Fallback,
            _ => StackArc::Local,
        },
        introduced_at: text(&raw.introduced_at),
        introduced_in: text(&raw.introduced_in),
        value: text(&raw.value),
        samples: raw.samples,
        spline: raw.spline,
        blocks: raw.blocks,
        winning: raw.winning,
        additive: raw.additive,
        session: raw.session,
        root_layer: raw.root_layer,
        edit_target: raw.edit_target,
        editable: raw.editable,
        reason: text(&raw.reason),
    }
}

fn space_switch(raw: &sys::ovrig_space_switch_t) -> SpaceSwitch {
    SpaceSwitch {
        prim: PathId(raw.prim),
        rig_root: PathId(raw.rig_root),
        control: PathId(raw.control),
        active: PathId(raw.active),
        channels: raw.channels.map(PathId),
        // SAFETY: the library keeps the labels valid until the next call
        // into the scene; they are copied out here.
        labels: unsafe {
            copied(raw.labels, raw.label_count)
                .iter()
                .map(|label| label.to_string_lossy())
                .collect()
        },
    }
}

/// Copies `count` items from a library-owned array.
///
/// # Safety
/// `data` must point to `count` readable items, or `count` must be zero.
unsafe fn copied<T: Copy>(data: *const T, count: u32) -> Vec<T> {
    if data.is_null() || count == 0 {
        return Vec::new();
    }
    std::slice::from_raw_parts(data, count as usize).to_vec()
}

/// Pairs a flat `x, y` array into points.
///
/// # Safety
/// `data` must point to `2 * count` readable floats, or `count` must be zero.
unsafe fn points(data: *const f32, count: u32) -> Vec<Vec2> {
    let flat = copied(data, count.saturating_mul(2));
    (0..flat.len() / 2)
        .map(|i| Vec2::new(flat[2 * i], flat[2 * i + 1]))
        .collect()
}

fn button_from(raw: &sys::ovrig_picker_button_t) -> PickerButton {
    // SAFETY: the library keeps every pointer in the record valid until the
    // next call into the scene; everything is copied out here.
    unsafe {
        PickerButton {
            prim: PathId(raw.prim),
            panel: raw.panel as usize,
            kind: PickerButtonKind::from_raw(raw.kind),
            live: raw.live,
            bold: raw.bold,
            alternate: raw.alternate,
            position: Vec2::new(raw.position[0], raw.position[1]),
            size: Vec2::new(raw.size[0], raw.size[1]),
            depth: raw.depth,
            rotation: raw.rotation,
            roundness: raw.roundness,
            slope_left: raw.slope_left,
            slope_right: raw.slope_right,
            stroke_width: raw.stroke_width,
            font_size: raw.font_size,
            fill: raw.fill,
            stroke: raw.stroke,
            text_color: raw.text_color,
            value_color: raw.value_color,
            shape: raw.shape.to_string_lossy(),
            direction: raw.direction.to_string_lossy(),
            text: raw.text.to_string_lossy(),
            text_align: raw.text_align.to_string_lossy(),
            command: raw.command.to_string_lossy(),
            mode: raw.mode.to_string_lossy(),
            polygon: points(raw.polygon, raw.polygon_count),
            bezier: points(raw.bezier, raw.bezier_count),
            controls: copied(raw.controls, raw.control_count)
                .into_iter()
                .map(PathId)
                .collect(),
            attribute: PathId(raw.attribute),
            attribute_labels: copied(raw.attribute_labels, raw.attribute_label_count)
                .iter()
                .map(|label| label.to_string_lossy())
                .collect(),
            mode_dial: PathId(raw.mode_dial),
            mirror: PathId(raw.mirror),
        }
    }
}

/// An element as `ovrig_subset_element_t` numbers it; `None` for one no
/// selection is made of.
fn element_code(element: SubsetElement) -> Option<u32> {
    match element {
        SubsetElement::Face => Some(sys::OVRIG_SUBSET_FACE as u32),
        SubsetElement::Point => Some(sys::OVRIG_SUBSET_POINT as u32),
        SubsetElement::Edge => Some(sys::OVRIG_SUBSET_EDGE as u32),
        SubsetElement::Other => None,
    }
}

fn empty_str() -> sys::ovrig_str_t {
    sys::ovrig_str_t {
        data: std::ptr::null(),
        size: 0,
    }
}

/// A stage opened by `ovrigScene`.
pub struct NativeScene {
    raw: *mut sys::ovrig_scene_t,
    range: TimeRange,
    profiles: std::collections::HashMap<PathId, ProfileReport>,
    profile_serial: u64,
    authored: u64,
    overriding: bool,
    previewing: bool,
    /// In a live session, so there is something to pump.
    live: bool,
    /// Whether that session's client sends animation curves.
    live_curves: bool,
    /// Answers that take long, read where a commit landed for the frames
    /// after it.
    foreseen: Memo,
    /// [`NativeScene::layout`] as of when they were read. No other edit
    /// changes them.
    foreseen_at: u64,
    /// The control wires, and their stamp (`ovrig_scene_wires_stamp`): most
    /// edits that change the others leave them, and so do most times.
    wires: Option<(u64, Vec<GuideLine>)>,
    /// The questions worth it: those asked so far that take long.
    long: BTreeSet<&'static str>,
    /// Changes read while settling, for the next poll.
    polled: Vec<Change>,
    /// The most faces a mesh with materials has had: a keyed material is read
    /// in every frame of play, and no mesh twice over for want of room.
    face_room: usize,
    /// The time last asked for.
    time: f64,
    /// The mover whose shapes were listed last.
    listed: Option<PathId>,
    /// The movers of each rig, and the layout they were read of.
    movers: RefCell<HashMap<PathId, (u64, Vec<MoverInfo>)>>,
    /// Whether what a workspace asks first is still to be read ahead.
    unread: bool,
}

impl NativeScene {
    fn compile_state(&self) -> sys::ovrig_compile_state_t {
        let mut state = sys::OVRIG_COMPILE_NONE;
        // SAFETY: a live scene; state outlives the call.
        unsafe { sys::ovrig_scene_compile_state(self.raw, &mut state) };
        state
    }

    /// Counts a write to the stage.
    fn wrote(&mut self) {
        self.authored += 1;
    }

    /// Another number after each edit of more than a mesh's numbers
    /// (`ovrig_scene_layout_stamp`).
    fn layout(&self) -> u64 {
        let mut stamp = 0;
        // SAFETY: a live scene; stamp outlives the call.
        unsafe { sys::ovrig_scene_layout_stamp(self.raw, &mut stamp) };
        stamp
    }

    /// The answers that still hold.
    fn foreseen(&mut self) -> &mut Memo {
        let now = self.layout();
        if self.foreseen_at != now {
            self.foreseen_at = now;
            self.foreseen = Memo::default();
        }
        &mut self.foreseen
    }

    /// Reads the answer to a question unless the one there is holds.
    fn ahead<T: Answer>(
        &mut self,
        name: &'static str,
        asked: u64,
        read: impl FnOnce(&mut NativeScene) -> T,
    ) -> T {
        if let Some(said) = self.foreseen().recall(name, asked) {
            return said;
        }
        let said = read(self);
        self.foreseen().keep(name, asked, &said);
        said
    }

    /// Answers a question that takes long: from what was read ahead, or by
    /// `read`.
    fn long<T: Answer>(
        &mut self,
        name: &'static str,
        asked: u64,
        read: impl FnOnce(&mut NativeScene) -> T,
    ) -> T {
        self.long.insert(name);
        self.ahead(name, asked, read)
    }

    fn read_movers(&self, rig: PathId) -> Vec<MoverInfo> {
        let mut n = 0;
        // SAFETY: n outlives the call.
        if unsafe { sys::ovrig_scene_mover_count(self.raw, rig.0, &mut n) } != 0 {
            return Vec::new();
        }
        (0..n)
            .filter_map(|i| {
                let mut info = sys::ovrig_mover_info_t::default();
                // SAFETY: info outlives the call.
                let status = unsafe { sys::ovrig_scene_mover_info(self.raw, rig.0, i, &mut info) };
                (status == 0).then(|| MoverInfo {
                    prim: PathId(info.prim),
                    rig_root: PathId(info.rig_root),
                    role: RigRole::from_raw(info.role),
                    space: PathId(info.space),
                    order: info.order,
                })
            })
            .collect()
    }

    fn wires(&mut self) -> &[GuideLine] {
        let stamp = |scene: &NativeScene| {
            let mut stamp = 0;
            // SAFETY: a live scene; stamp outlives the call.
            unsafe { sys::ovrig_scene_wires_stamp(scene.raw, &mut stamp) };
            stamp
        };
        if !matches!(&self.wires, Some((s, _)) if *s == stamp(self)) {
            let lines = self.read_guide_lines();
            // Asked again: only now is it known whether they vary over time.
            self.wires = Some((stamp(self), lines));
        }
        self.wires.as_ref().map_or(&[], |(_, lines)| lines)
    }

    fn read_guide_lines(&mut self) -> Vec<GuideLine> {
        let lines = filled(
            sys::ovrig_guide_line_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity lines; total outlives the call.
                unsafe { sys::ovrig_scene_guide_lines(self.raw, out, capacity, total) }
            },
        )
        .unwrap_or_default();
        if lines.is_empty() {
            return Vec::new();
        }
        let xyz = filled(0.0_f32, |out, capacity, total| {
            // SAFETY: out holds capacity floats, which is capacity / 3
            // points; total outlives the call.
            let status =
                unsafe { sys::ovrig_scene_guide_points(self.raw, out, capacity / 3, total) };
            // SAFETY: total is a valid pointer the call just wrote.
            unsafe { *total *= 3 };
            status
        })
        .unwrap_or_default();
        lines
            .iter()
            .filter_map(|raw| {
                let (first, count) = (raw.first as usize, raw.count as usize);
                let floats = xyz.get(3 * first..3 * (first + count))?;
                Some(GuideLine {
                    control: PathId(raw.control),
                    colour: Rgba::new(raw.rgba[0], raw.rgba[1], raw.rgba[2], raw.rgba[3]),
                    points: floats
                        .chunks(3)
                        .map(|p| [p[0] as f64, p[1] as f64, p[2] as f64])
                        .collect(),
                })
            })
            .collect()
    }

    fn read_exec_stack(&mut self, rig: PathId) -> Vec<ExecOp> {
        let raws = filled(sys::ovrig_exec_op_t::default(), |out, capacity, total| {
            // SAFETY: out holds capacity entries; total outlives the call.
            unsafe { sys::ovrig_scene_exec_stack(self.raw, rig.0, out, capacity, total) }
        })
        .unwrap_or_default();
        // Copy the views before the next call into the scene.
        let mut ops: Vec<ExecOp> = raws
            .iter()
            .map(|raw| ExecOp {
                prim: PathId(raw.prim),
                // SAFETY: the views are valid until the next call into the
                // scene, and are copied here.
                type_name: unsafe { raw.type_.to_string_lossy() },
                // SAFETY: as above.
                reason: unsafe { raw.reason.to_string_lossy() },
                kind: match raw.kind {
                    sys::OVRIG_EXEC_CONSTRAINT => ExecKind::Constraint,
                    sys::OVRIG_EXEC_SOLVER => ExecKind::Solver,
                    sys::OVRIG_EXEC_SKIPPED => ExecKind::Skipped,
                    _ => ExecKind::Mover,
                },
                ordinal: u32::try_from(raw.ordinal).ok(),
                targets: Vec::new(),
                enabled: raw.flags & sys::OVRIG_EXEC_ENABLED != 0,
            })
            .collect();
        for (index, op) in ops.iter_mut().enumerate() {
            let Ok(index) = u32::try_from(index) else {
                break;
            };
            op.targets = filled(0, |out, capacity, total| {
                // SAFETY: out holds capacity ids; total outlives the call.
                unsafe {
                    sys::ovrig_scene_exec_targets(self.raw, rig.0, index, out, capacity, total)
                }
            })
            .unwrap_or_default()
            .into_iter()
            .map(PathId)
            .collect();
        }
        ops
    }

    fn read_pose_interpolators(&mut self) -> Vec<PoseInterpolator> {
        let raws = filled(
            sys::ovrig_pose_interpolator_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity interpolators; total outlives
                // the call.
                unsafe { sys::ovrig_scene_pose_interpolators(self.raw, out, capacity, total) }
            },
        )
        .unwrap_or_default();
        raws.iter()
            .map(|raw| PoseInterpolator {
                interpolator: PathId(raw.interpolator),
                rig: PathId(raw.rig),
                driver: PathId(raw.driver),
                poses: raw.poses,
                enabled: raw.flags & sys::OVRIG_POSE_ENABLED != 0,
            })
            .collect()
    }

    fn read_interpolator_poses(&mut self, interpolator: PathId) -> Vec<Pose> {
        let raws = filled(sys::ovrig_pose_t::default(), |out, capacity, total| {
            // SAFETY: out holds capacity poses; total outlives the call.
            unsafe {
                sys::ovrig_scene_interpolator_poses(self.raw, interpolator.0, out, capacity, total)
            }
        })
        .unwrap_or_default();
        raws.iter()
            .map(|raw| Pose {
                pose: PathId(raw.pose),
                weight: PathId(raw.weight),
                target: PathId(raw.target),
                pose_type: match raw.pose_type {
                    sys::OVRIG_POSE_WHOLE => PoseType::Whole,
                    sys::OVRIG_POSE_TWIST => PoseType::Twist,
                    _ => PoseType::Swing,
                },
                enabled: raw.flags & sys::OVRIG_POSE_ENABLED != 0,
                neutral: raw.flags & sys::OVRIG_POSE_NEUTRAL != 0,
            })
            .collect()
    }

    fn read_pose_readers(&mut self, interpolator: PathId) -> Vec<PoseReader> {
        let raws = filled(
            sys::ovrig_pose_reader_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity readers; total outlives the call.
                unsafe {
                    sys::ovrig_scene_pose_readers(self.raw, interpolator.0, out, capacity, total)
                }
            },
        )
        .unwrap_or_default();
        let vector = |v: [f32; 3]| [f64::from(v[0]), f64::from(v[1]), f64::from(v[2])];
        raws.iter()
            .map(|raw| PoseReader {
                pose: PathId(raw.pose),
                frame: PathId(raw.frame),
                axis: vector(raw.axis),
                side: vector(raw.side),
                local_axis: vector(raw.local_axis),
                radius: f64::from(raw.radius),
                falloff: f64::from(raw.falloff),
                pose_type: match raw.pose_type {
                    sys::OVRIG_POSE_WHOLE => PoseType::Whole,
                    sys::OVRIG_POSE_TWIST => PoseType::Twist,
                    _ => PoseType::Swing,
                },
                enabled: raw.flags & sys::OVRIG_POSE_ENABLED != 0,
                neutral: raw.flags & sys::OVRIG_POSE_NEUTRAL != 0,
            })
            .collect()
    }

    fn changes(&mut self) -> Vec<Change> {
        const BATCH: usize = 64;
        let mut out = Vec::new();
        let mut buffer = [sys::ovrig_change_t::default(); BATCH];
        loop {
            let mut n = 0;
            // SAFETY: buffer holds BATCH changes; n outlives the call.
            let status = unsafe {
                sys::ovrig_scene_poll_changes(self.raw, buffer.as_mut_ptr(), BATCH as u32, &mut n)
            };
            if status != 0 {
                break;
            }
            let n = (n as usize).min(BATCH);
            out.extend(buffer[..n].iter().map(|c| Change {
                kind: ChangeKind::from_raw(c.kind),
                prim: PathId(c.path),
            }));
            if n < BATCH {
                break;
            }
        }
        out
    }

    /// Reads ahead what the tools that are open ask again after an edit.
    fn foresee(&mut self, stop: &dyn Fn() -> bool) {
        // The changes so far are the ones being read up on.
        let changes = self.changes();
        self.polled.extend(changes);
        if self.long.contains("guide_lines") && !stop() {
            self.wires();
        }
        // On a stage just opened, what a workspace not yet come to will ask.
        // None of it is there before the rigs are compiled.
        let first = self.unread && !self.compiling();
        if first || self.long.contains("exec_stack") {
            for rig in self.rigs() {
                if stop() {
                    return;
                }
                self.ahead("exec_stack", asked(&[&rig]), |s| s.read_exec_stack(rig));
            }
        }
        if (first || self.long.contains("pose_interpolators")) && !stop() {
            let said = self.ahead("pose_interpolators", asked(&[]), |s| {
                s.read_pose_interpolators()
            });
            for of in said.iter().map(|i| i.interpolator) {
                if stop() {
                    return;
                }
                self.ahead("interpolator_poses", asked(&[&of]), |s| {
                    s.read_interpolator_poses(of)
                });
                self.ahead("pose_readers", asked(&[&of]), |s| s.read_pose_readers(of));
            }
        }
        if first {
            // And what the menu over a mesh says of it: a press waits for it.
            let meshes: BTreeSet<PathId> = self.deformers().iter().map(|d| d.mesh).collect();
            for mesh in meshes {
                if stop() {
                    return;
                }
                if !self.shape_movers(mesh).is_empty() {
                    self.firing(mesh, &[]);
                }
                self.subsets(mesh);
            }
            if !stop() && !self.rigs().is_empty() {
                // SAFETY: plain call on a live scene. Refused, the first edit
                // does without.
                unsafe { sys::ovrig_scene_ready_edits(self.raw) };
            }
        }
        self.unread &= !first;
    }

    /// Opens a root layer.
    pub fn open(root_layer: &str) -> Result<NativeScene> {
        let desc = sys::ovrig_scene_desc_t {
            abi_version: ABI_VERSION,
            root_layer: sys::ovrig_str_t::borrowed(root_layer),
            load_payloads: true,
            worker_threads: 0,
        };
        let mut raw = std::ptr::null_mut();
        // SAFETY: desc and raw outlive the call; the library copies the path.
        check(unsafe { sys::ovrig_scene_open(&desc, &mut raw) }, "open")?;
        let mut scene = NativeScene {
            raw,
            range: TimeRange::default(),
            profiles: std::collections::HashMap::new(),
            profile_serial: 0,
            authored: 0,
            overriding: false,
            previewing: false,
            live: false,
            live_curves: false,
            foreseen: Memo::default(),
            wires: None,
            foreseen_at: 0,
            long: BTreeSet::new(),
            polled: Vec::new(),
            face_room: 0,
            time: f64::NAN,
            listed: None,
            movers: Default::default(),
            unread: true,
        };
        scene.range = scene.read_range()?;
        Ok(scene)
    }

    /// The stage's frame range as its layers author it now. An edit to the
    /// root layer's text, an undo or a live participant can move it.
    fn read_range(&self) -> Result<TimeRange> {
        let mut range = sys::ovrig_time_range_t::default();
        // SAFETY: range outlives the call.
        check(
            unsafe { sys::ovrig_scene_time_range(self.raw, &mut range) },
            "time_range",
        )?;
        Ok(TimeRange {
            start: range.start,
            end: range.end.max(range.start),
            fps: if range.frames_per_second > 0.0 {
                range.frames_per_second
            } else {
                TimeRange::default().fps
            },
        })
    }

    fn record(edit: *mut sys::ovrig_edit_t, command: &Command) -> Result<()> {
        let raw = match command {
            Command::SetValues {
                attribute,
                time,
                values,
            } => {
                let n = count(values.len(), "set_values")?;
                // SAFETY: edit is live until commit or cancel; values is
                // borrowed for the call and copied.
                unsafe { sys::ovrig_edit_set_doubles(edit, attribute.0, *time, values.as_ptr(), n) }
            }
            Command::SetElements {
                attribute,
                time,
                elements,
                values,
            } => {
                let n = count(elements.len(), "set_elements")?;
                let numbers = count(values.len(), "set_elements")?;
                // SAFETY: as above, for both arrays.
                unsafe {
                    sys::ovrig_edit_set_elements(
                        edit,
                        attribute.0,
                        *time,
                        elements.as_ptr(),
                        n,
                        values.as_ptr(),
                        numbers,
                    )
                }
            }
            Command::SetTexts {
                attribute,
                time,
                texts,
            } => {
                let views: Vec<sys::ovrig_str_t> = texts
                    .iter()
                    .map(|t| sys::ovrig_str_t::borrowed(t))
                    .collect();
                let n = count(views.len(), "set_texts")?;
                // SAFETY: the views and the text they borrow outlive the
                // call, which copies them.
                unsafe { sys::ovrig_edit_set_texts(edit, attribute.0, *time, views.as_ptr(), n) }
            }
            Command::SetTargets {
                relationship,
                targets,
            } => {
                let ids: Vec<u64> = targets.iter().map(|t| t.0).collect();
                let n = count(ids.len(), "set_targets")?;
                // SAFETY: as above.
                unsafe { sys::ovrig_edit_set_targets(edit, relationship.0, ids.as_ptr(), n) }
            }
            // SAFETY: as above; the strings are borrowed for the call.
            Command::DefinePrim { path, type_name } => unsafe {
                sys::ovrig_edit_define_prim(
                    edit,
                    sys::ovrig_str_t::borrowed(path),
                    sys::ovrig_str_t::borrowed(type_name),
                )
            },
            // SAFETY: as above.
            Command::RemovePrim { prim } => unsafe { sys::ovrig_edit_remove_prim(edit, prim.0) },
            // SAFETY: as above; the strings are borrowed for the call.
            Command::AddOperator {
                path,
                type_name,
                mesh,
                after,
            } => unsafe {
                sys::ovrig_edit_add_operator(
                    edit,
                    sys::ovrig_str_t::borrowed(path),
                    sys::ovrig_str_t::borrowed(type_name),
                    mesh.0,
                    after.map_or(PathId::INVALID.0, |p| p.0),
                )
            },
            // SAFETY: as above; the strings are borrowed for the call.
            Command::CreateAttribute {
                prim,
                name,
                type_name,
            } => unsafe {
                sys::ovrig_edit_create_attribute(
                    edit,
                    prim.0,
                    sys::ovrig_str_t::borrowed(name),
                    sys::ovrig_str_t::borrowed(type_name),
                )
            },
            Command::AnimLayer { target, edit: what } => {
                let (op, text) = match what {
                    AnimLayerEdit::Add { name } => (sys::OVRIG_ANIM_LAYER_ADD, name.as_str()),
                    AnimLayerEdit::Remove => (sys::OVRIG_ANIM_LAYER_REMOVE, ""),
                    AnimLayerEdit::Raise => (sys::OVRIG_ANIM_LAYER_RAISE, ""),
                    AnimLayerEdit::Lower => (sys::OVRIG_ANIM_LAYER_LOWER, ""),
                    AnimLayerEdit::Activate => (sys::OVRIG_ANIM_LAYER_ACTIVATE, ""),
                    AnimLayerEdit::Blend(AnimBlend::Replace) => {
                        (sys::OVRIG_ANIM_LAYER_BLEND, "replace")
                    }
                    AnimLayerEdit::Blend(AnimBlend::Combine) => {
                        (sys::OVRIG_ANIM_LAYER_BLEND, "combine")
                    }
                    AnimLayerEdit::Rename { name } => (sys::OVRIG_ANIM_LAYER_RENAME, name.as_str()),
                    AnimLayerEdit::Color(color) => (sys::OVRIG_ANIM_LAYER_COLOR, color.as_str()),
                    AnimLayerEdit::Duplicate => (sys::OVRIG_ANIM_LAYER_DUPLICATE, ""),
                    AnimLayerEdit::MergeDown => (sys::OVRIG_ANIM_LAYER_MERGE_DOWN, ""),
                };
                // SAFETY: as above; the text is borrowed for the call.
                unsafe {
                    sys::ovrig_edit_anim_layer(edit, target.0, op, sys::ovrig_str_t::borrowed(text))
                }
            }
            Command::Weight {
                mover,
                node,
                edit: what,
            } => {
                let node = node.map_or(0, |n| n.0);
                let mut values: Vec<f64> = Vec::new();
                let (op, text) = match what {
                    WeightEdit::Add(kind) => (sys::OVRIG_WEIGHT_ADD, kind.as_str()),
                    WeightEdit::Wrap => (sys::OVRIG_WEIGHT_WRAP, ""),
                    WeightEdit::Unwrap => (sys::OVRIG_WEIGHT_UNWRAP, ""),
                    WeightEdit::Remove => (sys::OVRIG_WEIGHT_REMOVE, ""),
                    WeightEdit::Mode(mode) => (sys::OVRIG_WEIGHT_SET_MODE, mode.as_str()),
                    WeightEdit::Strength(value) => {
                        values.push(*value);
                        (sys::OVRIG_WEIGHT_SET_STRENGTH, "")
                    }
                    WeightEdit::Invert(value) => {
                        values.push(*value);
                        (sys::OVRIG_WEIGHT_SET_INVERT, "")
                    }
                    WeightEdit::Falloff(lo, hi) => {
                        values.extend([*lo, *hi]);
                        (sys::OVRIG_WEIGHT_SET_FALLOFF, "")
                    }
                    WeightEdit::Values(weights) => {
                        values.extend(weights.iter().map(|w| f64::from(*w)));
                        (sys::OVRIG_WEIGHT_SET_VALUES, "")
                    }
                    WeightEdit::Sparse { points, rest } => {
                        for (index, weight) in points {
                            values.extend([f64::from(*index), f64::from(*weight)]);
                        }
                        values.push(f64::from(*rest));
                        (sys::OVRIG_WEIGHT_SET_SPARSE, "")
                    }
                    WeightEdit::Bind => (sys::OVRIG_WEIGHT_BIND, ""),
                };
                let count = u32::try_from(values.len()).unwrap_or(u32::MAX);
                // SAFETY: as above; the text and the values are borrowed
                // for the call, which copies them.
                unsafe {
                    sys::ovrig_edit_weight(
                        edit,
                        mover.0,
                        node,
                        op,
                        sys::ovrig_str_t::borrowed(text),
                        values.as_ptr(),
                        count,
                    )
                }
            }
            Command::SkinWeights {
                mover,
                influence,
                points,
                normalise,
            } => {
                let (indices, weights): (Vec<u32>, Vec<f32>) = points.iter().copied().unzip();
                let count = u32::try_from(indices.len()).unwrap_or(u32::MAX);
                // SAFETY: as above; both arrays hold count entries and
                // are borrowed for the call, which copies them.
                unsafe {
                    sys::ovrig_edit_skin_weights(
                        edit,
                        mover.0,
                        *influence,
                        indices.as_ptr(),
                        weights.as_ptr(),
                        count,
                        *normalise,
                    )
                }
            }
            Command::Sculpt(stroke) => {
                let none = StrokeRows::default();
                let own = (stroke.own.iter())
                    .map(shape_deltas)
                    .collect::<Result<Vec<_>>>()?;
                let raw = stroke_desc(stroke, &none, &own)?;
                // SAFETY: as above; the arrays hold count entries of the
                // target's numbers and are borrowed for the call, which
                // copies them.
                unsafe { sys::ovrig_edit_sculpt(edit, &raw) }
            }
            Command::Skin {
                mover,
                influences,
                locked,
                edit: what,
            } => {
                let mut raw = sys::ovrig_skin_edit_t {
                    op: sys::OVRIG_SKIN_REMOVE,
                    amount: 0.0,
                    mover: mover.0,
                    influences: influences.as_ptr(),
                    locked: locked.as_ptr(),
                    influence_count: count(influences.len(), "influences")?,
                    locked_count: count(locked.len(), "locks")?,
                    iterations: 1,
                    axis: 0,
                    from_positive: false,
                    clip: std::ptr::null(),
                };
                let given;
                match what {
                    SkinEdit::Remove => {}
                    SkinEdit::Prune { tolerance } => {
                        raw.op = sys::OVRIG_SKIN_PRUNE;
                        raw.amount = *tolerance;
                    }
                    SkinEdit::Smooth {
                        strength,
                        iterations,
                    } => {
                        raw.op = sys::OVRIG_SKIN_SMOOTH;
                        raw.amount = *strength;
                        raw.iterations = *iterations;
                    }
                    SkinEdit::Mirror {
                        axis,
                        from_positive,
                    } => {
                        raw.op = sys::OVRIG_SKIN_MIRROR;
                        raw.axis = *axis;
                        raw.from_positive = *from_positive;
                    }
                    SkinEdit::Paste { clip } => {
                        if clip.weights.len() != clip.points.len() * clip.influences.len() {
                            return Err(Error::new(
                                Status::InvalidArgument,
                                "a weight for each influence is needed at each point",
                            ));
                        }
                        given = sys::ovrig_skin_clip_t {
                            influences: clip.influences.as_ptr(),
                            influence_count: count(clip.influences.len(), "influences")?,
                            mesh_points: clip.point_count,
                            points: clip.points.as_ptr(),
                            weights: clip.weights.as_ptr(),
                            point_count: count(clip.points.len(), "points")?,
                        };
                        raw.op = sys::OVRIG_SKIN_PASTE;
                        raw.clip = &given;
                    }
                }
                // SAFETY: as above; the lists and the clip are borrowed for
                // the call, which copies them.
                unsafe { sys::ovrig_edit_skin(edit, &raw) }
            }
            Command::Shape(shape) => {
                let mut raw = sys::ovrig_shape_edit_t {
                    op: sys::OVRIG_SHAPE_CREATE,
                    prim: 0,
                    other: 0,
                    name: empty_str(),
                    shapes: std::ptr::null(),
                    shape_count: 0,
                    axis: 0,
                    amount: 0.0,
                    flag: false,
                    from_positive: false,
                    to: std::ptr::null(),
                    names: std::ptr::null(),
                    deltas: std::ptr::null(),
                    points: std::ptr::null(),
                    point_count: 0,
                };
                let name = |name: &str| sys::ovrig_str_t {
                    data: name.as_ptr().cast(),
                    size: name.len(),
                };
                // What stands beside each of the shapes.
                let (mut of, mut to, mut names, mut deltas) = (vec![], vec![], vec![], vec![]);
                let mut shapes_of = |shapes: &[PathId]| {
                    raw.shapes = shapes.as_ptr().cast();
                    count(shapes.len(), "shapes").map(|n| raw.shape_count = n)
                };
                // Those it is of, of the points of the shapes.
                let of_points = match shape {
                    ShapeEdit::Clear { points, .. }
                    | ShapeEdit::Scale { points, .. }
                    | ShapeEdit::Paste { points, .. } => &**points,
                    _ => &[],
                };
                raw.points = of_points.as_ptr();
                raw.point_count = count(of_points.len(), "points")?;
                (raw.op, raw.prim) = match shape {
                    ShapeEdit::Create {
                        mesh,
                        name: called,
                        shapes,
                        minimum,
                    } => {
                        shapes_of(shapes)?;
                        raw.name = name(called);
                        raw.flag = *minimum;
                        (sys::OVRIG_SHAPE_CREATE, mesh.0)
                    }
                    ShapeEdit::CreateAtPose {
                        mesh,
                        driver,
                        name: called,
                    } => {
                        raw.name = name(called);
                        raw.other = driver.map_or(0, |driver| driver.0);
                        (sys::OVRIG_SHAPE_CREATE_AT_POSE, mesh.0)
                    }
                    ShapeEdit::InBetween { shape, activation } => {
                        raw.amount = *activation;
                        (sys::OVRIG_SHAPE_IN_BETWEEN, shape.0)
                    }
                    ShapeEdit::Rename {
                        shape,
                        name: called,
                    } => {
                        raw.name = name(called);
                        (sys::OVRIG_SHAPE_RENAME, shape.0)
                    }
                    ShapeEdit::Duplicate { shapes } => {
                        for (shape, called) in shapes {
                            of.push(*shape);
                            names.push(name(called));
                        }
                        shapes_of(&of)?;
                        raw.names = names.as_ptr();
                        (sys::OVRIG_SHAPE_DUPLICATE, 0)
                    }
                    ShapeEdit::Remove { prims } => {
                        shapes_of(prims)?;
                        (sys::OVRIG_SHAPE_REMOVE, 0)
                    }
                    ShapeEdit::Turn { shapes, on } => {
                        shapes_of(shapes)?;
                        raw.flag = *on;
                        (sys::OVRIG_SHAPE_TURN, 0)
                    }
                    ShapeEdit::Clear { samples, .. } => {
                        shapes_of(samples)?;
                        (sys::OVRIG_SHAPE_SCALE, 0)
                    }
                    ShapeEdit::Scale {
                        samples, factor, ..
                    } => {
                        shapes_of(samples)?;
                        raw.amount = *factor;
                        (sys::OVRIG_SHAPE_SCALE, 0)
                    }
                    ShapeEdit::Combine {
                        shape,
                        shapes,
                        minimum,
                    } => {
                        shapes_of(shapes)?;
                        raw.flag = *minimum;
                        (sys::OVRIG_SHAPE_COMBINE, shape.0)
                    }
                    ShapeEdit::Mirror {
                        samples,
                        axis,
                        flip,
                        from_positive,
                    } => {
                        for (sample, other) in samples {
                            of.push(*sample);
                            to.push(other.map_or(0, |other| other.0));
                        }
                        shapes_of(&of)?;
                        raw.to = to.as_ptr();
                        raw.axis = *axis;
                        raw.flag = *flip;
                        raw.from_positive = *from_positive;
                        (sys::OVRIG_SHAPE_MIRROR, 0)
                    }
                    ShapeEdit::Paste { samples, add, .. } => {
                        for (sample, offsets) in samples {
                            of.push(*sample);
                            deltas.push(shape_deltas(offsets)?);
                        }
                        shapes_of(&of)?;
                        raw.deltas = deltas.as_ptr();
                        raw.flag = *add;
                        (sys::OVRIG_SHAPE_PASTE, 0)
                    }
                    ShapeEdit::Prune { samples, tolerance } => {
                        shapes_of(samples)?;
                        raw.amount = *tolerance;
                        (sys::OVRIG_SHAPE_PRUNE, 0)
                    }
                    ShapeEdit::GoToPose { pose, amount } => {
                        raw.amount = *amount as f32;
                        (sys::OVRIG_SHAPE_GO_TO_POSE, pose.0)
                    }
                };
                // SAFETY: as above; the names, the shapes and what is beside
                // them are borrowed for the call, which copies them.
                unsafe { sys::ovrig_edit_shape(edit, &raw) }
            }
            Command::Subset {
                mesh,
                name,
                edit: what,
            } => {
                let none: &[i32] = &[];
                let (op, text, indices) = match what {
                    SubsetEdit::Create { element, indices } => (
                        sys::OVRIG_SUBSET_CREATE,
                        element.token(),
                        indices.as_slice(),
                    ),
                    SubsetEdit::Indices(indices) => {
                        (sys::OVRIG_SUBSET_SET_INDICES, "", indices.as_slice())
                    }
                    SubsetEdit::Rename(to) => (sys::OVRIG_SUBSET_RENAME, to.as_str(), none),
                    SubsetEdit::Delete => (sys::OVRIG_SUBSET_DELETE, "", none),
                    SubsetEdit::Family(family) => {
                        (sys::OVRIG_SUBSET_SET_FAMILY, family.as_str(), none)
                    }
                    SubsetEdit::FamilyType(kind) => {
                        (sys::OVRIG_SUBSET_SET_FAMILY_TYPE, kind.as_str(), none)
                    }
                };
                let count = u32::try_from(indices.len()).unwrap_or(u32::MAX);
                // SAFETY: as above; the two texts and the indices are
                // borrowed for the call, which copies them.
                unsafe {
                    sys::ovrig_edit_subset(
                        edit,
                        mesh.0,
                        sys::ovrig_str_t::borrowed(name),
                        op,
                        sys::ovrig_str_t::borrowed(text),
                        indices.as_ptr(),
                        count,
                    )
                }
            }
            // SAFETY: as above.
            Command::SetTimeRange { start, end } => unsafe {
                sys::ovrig_edit_set_time_range(edit, *start, *end)
            },
            // SAFETY: as above.
            Command::SetActive { prim, active } => unsafe {
                sys::ovrig_edit_set_active(edit, prim.0, *active)
            },
            // SAFETY: as above.
            Command::MoveChild {
                prim,
                beside,
                after,
            } => unsafe {
                sys::ovrig_edit_move_child(
                    edit,
                    prim.0,
                    beside.map_or(PathId::INVALID.0, |p| p.0),
                    *after,
                )
            },
            // SAFETY: as above.
            Command::Clear { attribute } => unsafe { sys::ovrig_edit_clear(edit, attribute.0) },
            // SAFETY: as above; the key is borrowed for the call.
            Command::ClearOpinion {
                layer,
                prim,
                kind,
                key,
            } => unsafe {
                sys::ovrig_edit_clear_opinion(
                    edit,
                    *layer,
                    prim.0,
                    opinion_kind(*kind),
                    sys::ovrig_str_t::borrowed(key),
                )
            },
            // SAFETY: as above.
            Command::RemovePrimSpec { layer, prim } => unsafe {
                sys::ovrig_edit_remove_prim_spec(edit, *layer, prim.0)
            },
            Command::AddArc { prim, arc } => {
                let variants: Vec<sys::ovrig_str_t> = arc
                    .variants
                    .iter()
                    .map(|v| sys::ovrig_str_t::borrowed(v))
                    .collect();
                let variant_count = count(variants.len(), "add_arc")?;
                let raw = sys::ovrig_new_arc_t {
                    kind: arc_kind(arc.kind),
                    asset: sys::ovrig_str_t::borrowed(&arc.asset),
                    target: sys::ovrig_str_t::borrowed(&arc.target),
                    offset: arc.offset,
                    scale: arc.scale,
                    append: arc.append,
                    variants: variants.as_ptr(),
                    variant_count,
                };
                // SAFETY: as above; raw, its strings and variants are
                // borrowed for the call and copied.
                unsafe { sys::ovrig_edit_add_arc(edit, prim.0, &raw) }
            }
            Command::RemoveArc {
                layer,
                prim,
                kind,
                arm,
                index,
            } => {
                let index = count(*index, "remove_arc")?;
                // SAFETY: as above.
                unsafe {
                    sys::ovrig_edit_remove_arc(
                        edit,
                        *layer,
                        prim.0,
                        arc_kind(*kind),
                        arc_arm(*arm),
                        index,
                    )
                }
            }
            Command::EditCurve {
                attribute,
                edit: curve,
            } => {
                let mut raw = raw_curve_op(curve);
                let op = raw.wired("edit_curve")?;
                // SAFETY: as above; op and the times and keys it points to
                // are borrowed for the call and copied.
                unsafe { sys::ovrig_edit_curve(edit, attribute.0, op) }
            }
            Command::MoveArc {
                layer,
                prim,
                kind,
                arm,
                index,
                stronger,
            } => {
                let index = count(*index, "move_arc")?;
                // SAFETY: as above.
                unsafe {
                    sys::ovrig_edit_move_arc(
                        edit,
                        *layer,
                        prim.0,
                        arc_kind(*kind),
                        arc_arm(*arm),
                        index,
                        *stronger,
                    )
                }
            }
        };
        check(raw, "edit")
    }
}

// SAFETY: a scene is used by one thread at a time and can change hands
// between uses. `ovrigScene` keeps nothing in thread-local storage across
// calls except the last error, which `check` reads on the calling thread
// right after the call that set it; USD stages and RigExec evaluators
// have no thread affinity, only the rule that nothing reads a stage while
// it is written, which `&mut self` on one owner keeps.
unsafe impl Send for NativeScene {}

impl Drop for NativeScene {
    fn drop(&mut self) {
        // SAFETY: raw came from ovrig_scene_open and is closed once.
        unsafe { sys::ovrig_scene_close(self.raw) };
    }
}

/// A stroke for the library to read, which borrows all of these: `none` is
/// for one without rows, and `own` what it did to the offsets of several.
fn stroke_desc(
    stroke: &SculptStroke,
    none: &StrokeRows,
    own: &[sys::ovrig_shape_deltas_t],
) -> Result<sys::ovrig_stroke_t> {
    let rows = stroke.rows.as_ref().unwrap_or(none);
    let parts = match stroke.target {
        SculptTarget::Points { .. } | SculptTarget::Shape { .. } => 3,
        _ => 1,
    };
    let numbers = stroke.points.len() * parts;
    if stroke.before.len() != numbers || stroke.after.len() != numbers {
        return Err(Error::new(
            Status::InvalidArgument,
            "a stroke needs a value before and after for each point",
        ));
    }
    let cells = stroke.points.len() * rows.slots as usize;
    let whole = |(i, w): &(Vec<i32>, Vec<f32>)| i.len() == cells && w.len() == cells;
    if !whole(&rows.before) || !whole(&rows.after) {
        return Err(Error::new(
            Status::InvalidArgument,
            "a stroke needs a whole row before and after for each point",
        ));
    }
    Ok(sys::ovrig_stroke_t {
        target: sculpt_desc(&stroke.target)?,
        point_count: stroke.point_count,
        indices: stroke.points.as_ptr(),
        before: stroke.before.as_ptr(),
        after: stroke.after.as_ptr(),
        count: count(stroke.points.len(), "stroke")?,
        normalise: stroke.normalise,
        dabs: stroke.dabs,
        reached: 0,
        masked: 0,
        locked: 0,
        unnormalized: 0,
        seconds: stroke.seconds,
        slots: rows.slots,
        row_influences_before: rows.before.0.as_ptr(),
        row_weights_before: rows.before.1.as_ptr(),
        row_influences_after: rows.after.0.as_ptr(),
        row_weights_after: rows.after.1.as_ptr(),
        locks: rows.locked.as_ptr(),
        lock_count: count(rows.locked.len(), "locks")?,
        pose: stroke.pose,
        own: own.as_ptr(),
        own_count: count(own.len(), "samples")?,
    })
}

/// A target as the call it is for borrows it.
fn sculpt_desc(target: &SculptTarget) -> Result<sys::ovrig_sculpt_desc_t> {
    let mut desc = sys::ovrig_sculpt_desc_t {
        abi_version: ABI_VERSION,
        target: sys::OVRIG_SCULPT_POINTS,
        prim: 0,
        node: 0,
        samples: std::ptr::null(),
        influences: std::ptr::null(),
        count: 0,
        time: f64::NAN,
    };
    match target {
        SculptTarget::Points { mesh, time } => {
            desc.prim = mesh.0;
            desc.time = *time;
        }
        SculptTarget::Weights { mover, node } => {
            desc.target = sys::OVRIG_SCULPT_WEIGHTS;
            desc.prim = mover.0;
            desc.node = node.0;
        }
        SculptTarget::Influence { mover, influences } => {
            desc.target = sys::OVRIG_SCULPT_INFLUENCE;
            desc.prim = mover.0;
            desc.influences = influences.as_ptr();
            desc.count = count(influences.len(), "influences")?;
        }
        SculptTarget::Shape { mesh, samples } => {
            desc.target = sys::OVRIG_SCULPT_SHAPE;
            desc.prim = mesh.0;
            desc.samples = samples.as_ptr().cast();
            desc.count = count(samples.len(), "samples")?;
        }
    }
    Ok(desc)
}

/// Offsets as the call they are for borrows them.
fn shape_deltas(deltas: &ShapeDeltas) -> Result<sys::ovrig_shape_deltas_t> {
    if deltas.points.len() != deltas.offsets.len() {
        return Err(Error::new(
            Status::InvalidArgument,
            "an offset a point is needed",
        ));
    }
    Ok(sys::ovrig_shape_deltas_t {
        points: deltas.points.as_ptr(),
        offsets: deltas.offsets.as_ptr().cast(),
        count: count(deltas.points.len(), "offsets")?,
    })
}

/// Offsets a call lent.
///
/// # Safety
/// What `raw` points to is live.
unsafe fn lent_deltas(raw: &sys::ovrig_shape_deltas_t) -> ShapeDeltas {
    // SAFETY: the caller's word.
    unsafe {
        ShapeDeltas {
            points: lent(raw.points, raw.count as usize).to_vec(),
            offsets: lent(raw.offsets.cast::<[f32; 3]>(), raw.count as usize).to_vec(),
        }
    }
}

const NO_CLIP: sys::ovrig_skin_clip_t = sys::ovrig_skin_clip_t {
    influences: std::ptr::null(),
    influence_count: 0,
    mesh_points: 0,
    points: std::ptr::null(),
    weights: std::ptr::null(),
    point_count: 0,
};

/// `count` items a call lent, or none for none.
///
/// # Safety
/// `from` is null or has `count` items that live as long as `'a`.
unsafe fn lent<'a, T>(from: *const T, count: usize) -> &'a [T] {
    if from.is_null() || count == 0 {
        &[]
    } else {
        // SAFETY: the caller's word.
        unsafe { std::slice::from_raw_parts(from, count) }
    }
}

/// `ovrig_sculpt_t`.
#[derive(Debug)]
struct NativeSculpt {
    raw: *mut sys::ovrig_sculpt_t,
    target: SculptTarget,
    unposed: std::sync::OnceLock<String>,
}

// SAFETY: a mesh in hand is used by one thread at a time and can change
// hands between uses. The arrays it shares with a stage are USD's, whose
// counts are atomic and whose writers copy first. A shape's holds the stage
// and a private one over the same layers too: neither is touched but under the
// library's lock on layers, by whichever thread finds how the shape stands or
// lands its stroke, and the private one is let go of under that lock as well,
// not by the thread that drops this.
unsafe impl Send for NativeSculpt {}

impl Drop for NativeSculpt {
    fn drop(&mut self) {
        // SAFETY: raw came from ovrig_scene_sculpt_open and is closed once.
        unsafe { sys::ovrig_sculpt_close(self.raw) };
    }
}

/// What a shape's standing is found through, its rig is made ready, or a mesh
/// is before it is opened.
struct NativeStanding(*mut sys::ovrig_standing_t);

// SAFETY: it may be found on any thread, and shares with the mesh only what
// its state says is written.
unsafe impl Send for NativeStanding {}

impl NativeStanding {
    fn find(&self) {
        // SAFETY: the pointer is live until it is dropped. What comes of it
        // the mesh says.
        unsafe { sys::ovrig_standing_find(self.0) };
    }

    /// For a thread of its own to do.
    fn finds(self) -> Box<dyn FnOnce() + Send> {
        Box::new(move || self.find())
    }
}

impl Drop for NativeStanding {
    fn drop(&mut self) {
        // SAFETY: it came from ovrig_sculpt_standing and is closed once.
        unsafe { sys::ovrig_standing_close(self.0) };
    }
}

/// A stroke the stage is asked about.
struct NativeTrial(*mut sys::ovrig_trial_t);

// SAFETY: it has all it needs, and what of the mesh it shares it locks.
unsafe impl Send for NativeTrial {}

impl NativeTrial {
    fn find(&self) -> Result<()> {
        // SAFETY: the pointer is live until it is dropped.
        match unsafe { sys::ovrig_trial_find(self.0) } {
            0 => Ok(()),
            raw => {
                // SAFETY: as in `last_error`.
                let why = unsafe { sys::ovrig_scene_last_error().to_string_lossy() };
                Err(Error::new(Status::from_raw(raw), why))
            }
        }
    }
}

impl Drop for NativeTrial {
    fn drop(&mut self) {
        // SAFETY: it came from ovrig_sculpt_trial and is closed once.
        unsafe { sys::ovrig_trial_close(self.0) };
    }
}

const NO_POSE: sys::ovrig_sculpt_pose_t = sys::ovrig_sculpt_pose_t {
    effect: 0.0,
    singular_count: 0,
    singular: std::ptr::null(),
    limited: std::ptr::null(),
    limited_count: 0,
    part_count: 0,
    parts: std::ptr::null(),
    refused: std::ptr::null(),
    refused_count: 0,
    seconds: 0.0,
};

const NO_CHANGE: sys::ovrig_sculpt_change_t = sys::ovrig_sculpt_change_t {
    indices: std::ptr::null(),
    values: std::ptr::null(),
    count: 0,
};

impl NativeSculpt {
    /// How many numbers a value is.
    fn parts(&self) -> usize {
        match self.target {
            SculptTarget::Points { .. } | SculptTarget::Shape { .. } => 3,
            _ => 1,
        }
    }

    /// The influences a call says what they have of.
    fn told(
        &self,
        call: impl FnOnce(*mut *const sys::ovrig_skin_share_t, *mut u32) -> i32,
    ) -> Vec<SkinShare> {
        let (mut shares, mut total) = (std::ptr::null(), 0);
        if call(&mut shares, &mut total) != 0 {
            return Vec::new();
        }
        // SAFETY: the call lent them until the next, and this thread, which
        // alone has the object, copies them before it.
        let shares = unsafe { lent(shares, total as usize) };
        (shares.iter())
            .map(|raw| SkinShare {
                influence: raw.influence,
                points: raw.points,
                mean: raw.mean,
                most: raw.most,
            })
            .collect()
    }

    /// What a call lent, for as long as the object is not called again.
    fn change(&mut self, raw: sys::ovrig_sculpt_change_t) -> SculptChange<'_> {
        let count = raw.count as usize;
        // SAFETY: the call filled raw in: count points and a value each,
        // which live until the next call, and that needs `self`.
        unsafe {
            SculptChange {
                points: lent(raw.indices, count),
                values: lent(raw.values, count * self.parts()),
            }
        }
    }
}

impl Sculpt for NativeSculpt {
    fn target(&self) -> &SculptTarget {
        &self.target
    }

    fn prepare(&mut self) -> Result<()> {
        // SAFETY: raw is live and this thread has it.
        check(unsafe { sys::ovrig_sculpt_prepare(self.raw) }, "sculpt")
    }

    fn standing(&self) -> Option<Box<dyn FnOnce() + Send>> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: the mesh is live; raw outlives the call.
        let given = unsafe { sys::ovrig_sculpt_standing(self.raw, &mut raw) };
        (given == 0).then(|| NativeStanding(raw).finds())
    }

    fn info(&self) -> SculptInfo {
        let mut raw = sys::ovrig_sculpt_info_t::default();
        // SAFETY: raw is live; the struct outlives the call.
        unsafe { sys::ovrig_sculpt_info(self.raw, &mut raw) };
        SculptInfo {
            mesh: PathId(raw.mesh),
            points: raw.point_count,
            faces: raw.face_count,
            deformed: raw.deformed,
            bounds: [raw.bounds_min, raw.bounds_max],
        }
    }

    fn pose(&self) -> Option<SculptPose> {
        let mut raw = NO_POSE;
        // SAFETY: raw is live; what the call lends is copied at once.
        unsafe {
            (sys::ovrig_sculpt_pose(self.raw, &mut raw) == 0).then(|| SculptPose {
                effect: raw.effect,
                parts: lent(raw.parts, raw.part_count as usize).to_vec(),
                refused: lent(raw.refused, raw.refused_count as usize)
                    .iter()
                    .map(|one| (PathId(one.sample), one.reason.to_string_lossy()))
                    .collect(),
                singular: lent(raw.singular, raw.singular_count as usize).to_vec(),
                limited: lent(raw.limited, raw.limited_count as usize).to_vec(),
                seconds: raw.seconds,
            })
        }
    }

    fn unposed(&self) -> Option<&str> {
        if self.unposed.get().is_none() {
            let mut raw = NO_POSE;
            // SAFETY: raw is live and outlives the call.
            let said = unsafe { sys::ovrig_sculpt_pose(self.raw, &mut raw) };
            if Status::from_raw(said) == Status::InvalidArgument {
                let why = check(said, "sculpt").err().map(|e| e.message);
                let _ = self.unposed.set(why.unwrap_or_default());
            }
        }
        self.unposed.get().map(String::as_str)
    }

    fn values(&self) -> &[f32] {
        let (mut values, mut count) = (std::ptr::null(), 0);
        // SAFETY: both outputs outlive the call; what it lends stands until
        // a call that changes the object, and those need `&mut self`.
        unsafe {
            sys::ovrig_sculpt_values(self.raw, &mut values, &mut count);
            lent(values, count as usize)
        }
    }

    fn skin(&self) -> Option<SkinRows<'_>> {
        let mut raw = sys::ovrig_skin_rows_t {
            point_count: 0,
            slots: 0,
            influences: std::ptr::null(),
            weights: std::ptr::null(),
        };
        // SAFETY: raw outlives the call; what it lends stands until a call
        // that changes the object, and those need `&mut self`.
        unsafe {
            if sys::ovrig_sculpt_skin(self.raw, &mut raw) != 0 {
                return None;
            }
            let n = raw.point_count as usize * raw.slots as usize;
            Some(SkinRows {
                slots: raw.slots,
                influences: lent(raw.influences, n),
                weights: lent(raw.weights, n),
            })
        }
    }

    fn scaled(&mut self, factor: f32, points: &[u32]) -> Result<SculptChange<'_>> {
        let many = count(points.len(), "points")?;
        let mut change = NO_CHANGE;
        // SAFETY: points holds many; the change outlives the call.
        check(
            unsafe {
                sys::ovrig_sculpt_scaled(self.raw, factor, points.as_ptr(), many, &mut change)
            },
            "sculpt",
        )?;
        Ok(self.change(change))
    }

    fn scaled_ahead(&self) -> Option<Box<dyn FnOnce() + Send>> {
        let mut stands = true;
        // SAFETY: the mesh is live; stands outlives the call.
        let told = unsafe { sys::ovrig_sculpt_stands(self.raw, &mut stands) };
        (told == 0 && !stands).then(|| self.standing()).flatten()
    }

    fn trial(&self, stroke: &SculptStroke, n: usize) -> Option<Trial> {
        let none = StrokeRows::default();
        let desc = stroke_desc(stroke, &none, &[]).ok()?;
        let n = u32::try_from(n).ok()?;
        let mut raw = std::ptr::null_mut();
        // SAFETY: the mesh is live, desc borrows the stroke for the call,
        // which copies it, and raw outlives it.
        let given = unsafe { sys::ovrig_sculpt_trial(self.raw, &desc, n, &mut raw) };
        let trial = (given == 0).then(|| NativeTrial(raw))?;
        Some(Box::new(move || trial.find()))
    }

    fn shares(&self, points: &[u32]) -> Vec<SkinShare> {
        let many = points.len() as u32;
        self.told(|out, total| {
            // SAFETY: points holds many entries; both outputs outlive the
            // call.
            unsafe { sys::ovrig_sculpt_shares(self.raw, points.as_ptr(), many, out, total) }
        })
    }

    fn neighbours(&self, influences: &[u32], least: f32) -> Vec<SkinShare> {
        let many = influences.len() as u32;
        self.told(|out, total| {
            // SAFETY: as in `shares`.
            unsafe {
                sys::ovrig_sculpt_neighbours(self.raw, influences.as_ptr(), many, least, out, total)
            }
        })
    }

    fn aim(&mut self, influences: &[u32]) -> Result<()> {
        let many = count(influences.len(), "influences")?;
        // SAFETY: raw is live and this thread has it; influences holds many.
        check(
            unsafe { sys::ovrig_sculpt_aim(self.raw, influences.as_ptr(), many) },
            "sculpt",
        )?;
        if let SculptTarget::Influence { influences: on, .. } = &mut self.target {
            *on = influences.to_vec();
        }
        Ok(())
    }

    fn mirrored(&mut self, axis: u32) -> Result<SculptMirror> {
        let mut raw = sys::ovrig_sculpt_mirror_t {
            paired: 0,
            seam: 0,
            unmatched: 0,
            influence_count: 0,
            influences: std::ptr::null(),
        };
        // SAFETY: raw outlives the call and this thread has the object.
        check(
            unsafe { sys::ovrig_sculpt_mirror(self.raw, axis.saturating_add(1), &mut raw) },
            "sculpt",
        )?;
        Ok(SculptMirror {
            paired: raw.paired,
            seam: raw.seam,
            unmatched: raw.unmatched,
            // SAFETY: lent until the next call; copied at once.
            influences: unsafe { lent(raw.influences, raw.influence_count as usize) }.to_vec(),
        })
    }

    fn cast(&self, origin: math::Vec3, direction: math::Vec3) -> Option<SculptHit> {
        let mut raw = sys::ovrig_sculpt_hit_t::default();
        // SAFETY: both arrays hold three doubles; the hit outlives the call.
        let met = unsafe {
            sys::ovrig_sculpt_cast(self.raw, origin.as_ptr(), direction.as_ptr(), &mut raw)
        };
        (met == 0).then_some(SculptHit {
            face: raw.face,
            point: raw.point,
            position: raw.position,
            normal: raw.normal,
            distance: raw.distance,
        })
    }

    fn reach(
        &mut self,
        position: math::Vec3,
        face: u32,
        radius: f64,
        distance: BrushDistance,
    ) -> SurfaceReach {
        let mut raw = sys::ovrig_sculpt_reach_t {
            points: std::ptr::null(),
            distances: std::ptr::null(),
            count: 0,
            rim: std::ptr::null(),
            rim_count: 0,
        };
        // SAFETY: position holds three doubles and raw outlives the call,
        // which lends what it names until the next; it is copied here.
        unsafe {
            let said = sys::ovrig_sculpt_reach(
                self.raw,
                position.as_ptr(),
                face,
                radius,
                distance as i32,
                &mut raw,
            );
            if said != 0 {
                return SurfaceReach::default();
            }
            let n = raw.count as usize;
            SurfaceReach {
                points: lent(raw.points, n)
                    .iter()
                    .copied()
                    .zip(lent(raw.distances, n).iter().copied())
                    .collect(),
                rim: lent(raw.rim, raw.rim_count as usize * 6)
                    .as_chunks::<6>()
                    .0
                    .iter()
                    .map(|s| s.map(f64::from))
                    .map(|[a, b, c, d, e, f]| [[a, b, c], [d, e, f]])
                    .collect(),
            }
        }
    }

    fn begin(&mut self, brush: &Brush) -> Result<()> {
        let raw = sys::ovrig_brush_t {
            kind: brush.kind as i32,
            distance: brush.distance as i32,
            radius: brush.radius,
            strength: brush.strength,
            hardness: brush.hardness,
            curve: brush.curve.as_ptr(),
            curve_count: count(brush.curve.len(), "brush")?,
            spacing: brush.spacing,
            dabs_per_second: brush.dabs_per_second,
            pressure_to_radius: brush.pressure_to_radius,
            pressure_to_strength: brush.pressure_to_strength,
            tilt_to_stretch: brush.tilt_to_stretch,
            front_faces_only: brush.front_faces_only,
            invert: brush.invert,
            iterations: brush.iterations,
            preserve_volume: brush.preserve_volume,
            plane_offset: brush.plane_offset,
            value: brush.value,
            end_value: brush.end_value,
            accumulate: brush.accumulate,
            normalise: brush.normalise,
            all_influences: brush.all_influences,
            locked: brush.locked.as_ptr(),
            locked_count: count(brush.locked.len(), "locks")?,
            mirror: brush.mirror.map_or(0, |axis| axis.saturating_add(1)),
        };
        // SAFETY: the brush, its curve and its locks are borrowed for the
        // call.
        check(unsafe { sys::ovrig_sculpt_begin(self.raw, &raw) }, "sculpt")
    }

    fn dab(&mut self, samples: &[BrushSample]) -> Result<SculptChange<'_>> {
        let raw: Vec<sys::ovrig_brush_sample_t> = samples
            .iter()
            .map(|s| sys::ovrig_brush_sample_t {
                position: s.position,
                normal: s.normal,
                view: s.view,
                tilt: s.tilt,
                pressure: s.pressure,
                amount: s.amount,
                time: s.time,
            })
            .collect();
        let mut change = NO_CHANGE;
        // SAFETY: raw holds that many samples, borrowed for the call.
        check(
            unsafe {
                sys::ovrig_sculpt_dab(
                    self.raw,
                    raw.as_ptr(),
                    count(raw.len(), "samples")?,
                    &mut change,
                )
            },
            "sculpt",
        )?;
        Ok(self.change(change))
    }

    fn end(&mut self) -> Result<(SculptStroke, SculptChange<'_>)> {
        let mut raw = sys::ovrig_stroke_t {
            target: sculpt_desc(&self.target)?,
            point_count: 0,
            indices: std::ptr::null(),
            before: std::ptr::null(),
            after: std::ptr::null(),
            count: 0,
            normalise: false,
            dabs: 0,
            reached: 0,
            masked: 0,
            locked: 0,
            unnormalized: 0,
            seconds: 0.0,
            slots: 0,
            row_influences_before: std::ptr::null(),
            row_weights_before: std::ptr::null(),
            row_influences_after: std::ptr::null(),
            row_weights_after: std::ptr::null(),
            locks: std::ptr::null(),
            lock_count: 0,
            pose: 0,
            own: std::ptr::null(),
            own_count: 0,
        };
        let mut change = NO_CHANGE;
        // SAFETY: both outlive the call.
        check(
            unsafe { sys::ovrig_sculpt_end(self.raw, &mut raw, &mut change) },
            "sculpt",
        )?;
        let (n, numbers) = (raw.count as usize, raw.count as usize * self.parts());
        let cells = n * raw.slots as usize;
        // SAFETY: the call lent count points and their values before and
        // after, and with slots a row of that many each, which are copied
        // before the object is called again.
        let stroke = unsafe {
            SculptStroke {
                target: self.target.clone(),
                own: lent(raw.own, raw.own_count as usize)
                    .iter()
                    .map(|own| lent_deltas(own))
                    .collect(),
                point_count: raw.point_count,
                points: lent(raw.indices, n).to_vec(),
                before: lent(raw.before, numbers).to_vec(),
                after: lent(raw.after, numbers).to_vec(),
                normalise: raw.normalise,
                rows: (raw.slots > 0).then(|| StrokeRows {
                    slots: raw.slots,
                    before: (
                        lent(raw.row_influences_before, cells).to_vec(),
                        lent(raw.row_weights_before, cells).to_vec(),
                    ),
                    after: (
                        lent(raw.row_influences_after, cells).to_vec(),
                        lent(raw.row_weights_after, cells).to_vec(),
                    ),
                    locked: lent(raw.locks, raw.lock_count as usize).to_vec(),
                }),
                dabs: raw.dabs,
                seconds: raw.seconds,
                pose: raw.pose,
            }
        };
        Ok((stroke, self.change(change)))
    }

    fn cancel(&mut self) -> Result<SculptChange<'_>> {
        let mut change = NO_CHANGE;
        // SAFETY: the change outlives the call.
        check(
            unsafe { sys::ovrig_sculpt_cancel(self.raw, &mut change) },
            "sculpt",
        )?;
        Ok(self.change(change))
    }

    fn hold(&mut self, points: &[u32], values: &[f64]) -> Result<SculptChange<'_>> {
        if values.len() != points.len() * 3 {
            return Err(Error::new(
                Status::InvalidArgument,
                "a point held needs three numbers",
            ));
        }
        let mut change = NO_CHANGE;
        // SAFETY: points holds count entries and values three for each,
        // both borrowed for the call.
        check(
            unsafe {
                sys::ovrig_sculpt_hold(
                    self.raw,
                    points.as_ptr(),
                    values.as_ptr(),
                    count(points.len(), "points")?,
                    &mut change,
                )
            },
            "sculpt",
        )?;
        Ok(self.change(change))
    }

    fn keep(&mut self) -> Result<()> {
        // SAFETY: raw is live.
        check(unsafe { sys::ovrig_sculpt_keep(self.raw) }, "sculpt")
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// The search trees of the meshes a ray is cast at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TouchTrees {
    /// The meshes a ray asks...
    pub meshes: u32,
    /// ...and of those, the ones that have a tree.
    pub ready: u32,
    /// How often one was made from nothing.
    pub built: u64,
}

impl NativeScene {
    /// What the next cast finds made, for a test: asking makes none.
    pub fn touch_trees(&mut self) -> TouchTrees {
        let mut trees = TouchTrees::default();
        // SAFETY: the three outlive the call.
        unsafe {
            sys::ovrig_scene_touch_trees(
                self.raw,
                &mut trees.meshes,
                &mut trees.ready,
                &mut trees.built,
            )
        };
        trees
    }
}

impl Scene for NativeScene {
    fn path_id(&mut self, path: &str) -> Result<PathId> {
        let mut id = 0;
        // SAFETY: the path is borrowed for the call only.
        check(
            unsafe {
                sys::ovrig_scene_path_id(self.raw, sys::ovrig_str_t::borrowed(path), &mut id)
            },
            "path_id",
        )?;
        Ok(PathId(id))
    }

    fn path_text(&self, id: PathId) -> Result<String> {
        let mut text = empty_str();
        // SAFETY: the returned view lives as long as the scene; copied at once.
        check(
            unsafe { sys::ovrig_scene_path_text(self.raw, id.0, &mut text) },
            "path_text",
        )?;
        Ok(unsafe { text.to_string_lossy() })
    }

    fn time_range(&self) -> TimeRange {
        // Read afresh: the range opened with is stale once the text editor,
        // an undo or a live session changes startTimeCode or endTimeCode.
        self.read_range().unwrap_or(self.range)
    }

    fn set_time(&mut self, time: f64) -> Result<()> {
        if self.time != time {
            self.time = time;
            self.foreseen = Memo::default();
        }
        // SAFETY: plain value call on a live scene.
        check(
            unsafe { sys::ovrig_scene_set_time(self.raw, time) },
            "set_time",
        )
    }

    fn take_pose(&mut self) -> Option<PosePacket> {
        // SAFETY: a zeroed packet is a valid out-parameter (null pointers,
        // zero counts).
        let mut packet: sys::ovrig_pose_packet_t = unsafe { std::mem::zeroed() };
        // SAFETY: packet outlives the call.
        let status = unsafe { sys::ovrig_scene_acquire_pose(self.raw, &mut packet) };
        if Status::from_raw(status) != Status::Ok {
            return None;
        }
        let pose = copy_packet(&packet);
        // SAFETY: the packet was acquired above and is released once, after
        // everything was copied out.
        unsafe { sys::ovrig_scene_release_pose(self.raw, &packet) };
        Some(pose)
    }

    fn bad_rig(&mut self) -> Option<BadRig> {
        // SAFETY: a zeroed one is a valid out-parameter.
        let mut bad: sys::ovrig_bad_rig_t = unsafe { std::mem::zeroed() };
        // SAFETY: bad outlives the call.
        if unsafe { sys::ovrig_scene_bad_rig(self.raw, &mut bad) } != 0 {
            return None;
        }
        let (mesh, points) = (PathId(bad.mesh), bad.point_count);
        Some(BadRig {
            rig: PathId(bad.rig),
            stands: bad.stands,
            fault: match bad.fault {
                1 => RigFault::SkinWeights { mesh, points },
                2 => RigFault::SkinJoints { mesh, points },
                3 => RigFault::SkinCount { mesh },
                4 => RigFault::Mover { mover: mesh },
                _ => RigFault::Other { mesh },
            },
            // SAFETY: a view of the scene's, which stays until it evaluates.
            reason: unsafe { bad.reason.to_string_lossy() }.trim().to_string(),
        })
    }

    fn pose_at(&mut self, time: f64) -> Option<PosePacket> {
        // SAFETY: a zeroed packet is a valid out-parameter.
        let mut packet: sys::ovrig_pose_packet_t = unsafe { std::mem::zeroed() };
        // SAFETY: packet outlives the call.
        let status = unsafe { sys::ovrig_scene_pose_at(self.raw, time, &mut packet) };
        // The packet's arrays stay until the next pose_at.
        (status == 0).then(|| copy_packet(&packet))
    }

    fn pose_keyed(&mut self, time: f64, key_time: f64) -> Option<PosePacket> {
        // SAFETY: a zeroed packet is a valid out-parameter.
        let mut packet: sys::ovrig_pose_packet_t = unsafe { std::mem::zeroed() };
        // SAFETY: packet outlives the call.
        let status = unsafe { sys::ovrig_scene_pose_keyed(self.raw, time, key_time, &mut packet) };
        (status == 0).then(|| copy_packet(&packet))
    }

    fn ghost_layer(&mut self, tints: &[Rgba]) -> Option<(String, Vec<PathId>)> {
        let rgba: Vec<f32> = tints.iter().flat_map(|t| [t.r, t.g, t.b, t.a]).collect();
        let ghosts = u32::try_from(tints.len()).ok()?;
        let mut text = sys::ovrig_str_t {
            data: std::ptr::null(),
            size: 0,
        };
        let meshes = filled(0u64, |out, capacity, total| {
            // SAFETY: rgba holds four floats a ghost, out has capacity
            // entries, and text and total outlive the call.
            unsafe {
                sys::ovrig_scene_ghost_layer(
                    self.raw,
                    rgba.as_ptr(),
                    ghosts,
                    &mut text,
                    out,
                    capacity,
                    total,
                )
            }
        })?;
        if text.data.is_null() {
            return None;
        }
        // SAFETY: the text is `size` bytes the scene keeps until the next
        // ghost_layer.
        let bytes = unsafe { std::slice::from_raw_parts(text.data.cast::<u8>(), text.size) };
        Some((
            String::from_utf8_lossy(bytes).into_owned(),
            meshes.into_iter().map(PathId).collect(),
        ))
    }

    fn overriding(&self) -> bool {
        self.overriding || self.previewing
    }

    fn lend(&mut self, lent: bool) -> u64 {
        let mut breaches = 0;
        // SAFETY: breaches outlives the call.
        unsafe { sys::ovrig_scene_lend(self.raw, lent, &mut breaches) };
        breaches
    }

    fn rigs(&self) -> Vec<PathId> {
        let mut n = 0;
        // SAFETY: n outlives the call.
        if unsafe { sys::ovrig_scene_rig_count(self.raw, &mut n) } != 0 {
            return Vec::new();
        }
        (0..n)
            .filter_map(|i| {
                let mut root = 0;
                // SAFETY: root outlives the call.
                let status = unsafe { sys::ovrig_scene_rig_root(self.raw, i, &mut root) };
                (status == 0).then_some(PathId(root))
            })
            .collect()
    }

    fn movers(&self, rig: PathId) -> Vec<MoverInfo> {
        // Several tools ask in every frame, and a character has thousands.
        let now = self.layout();
        if let Some((_, said)) = (self.movers.borrow().get(&rig)).filter(|(at, _)| *at == now) {
            return said.clone();
        }
        let said = self.read_movers(rig);
        // Asking may have had the rig compiled.
        let kept = (self.layout(), said.clone());
        self.movers.borrow_mut().insert(rig, kept);
        said
    }
    fn layers(&self) -> Vec<String> {
        let mut n = 0;
        // SAFETY: n outlives the call.
        if unsafe { sys::ovrig_scene_layer_count(self.raw, &mut n) } != 0 {
            return Vec::new();
        }
        (0..n)
            .filter_map(|i| {
                let mut text = empty_str();
                // SAFETY: text outlives the call; the view is copied before
                // the next call.
                let status = unsafe { sys::ovrig_scene_layer_identifier(self.raw, i, &mut text) };
                (status == 0).then(|| unsafe { text.to_string_lossy() })
            })
            .collect()
    }

    fn set_edit_target(&mut self, layer: u32) -> Result<()> {
        self.wrote();
        // SAFETY: plain value call on a live scene.
        check(
            unsafe { sys::ovrig_scene_set_edit_target(self.raw, layer) },
            "set_edit_target",
        )
    }

    fn apply(&mut self, transaction: &Transaction) -> Result<()> {
        self.wrote();
        let mut edit = std::ptr::null_mut();
        // SAFETY: the label is borrowed for the call; edit is owned below.
        check(
            unsafe {
                sys::ovrig_scene_begin_edit(
                    self.raw,
                    sys::ovrig_str_t::borrowed(&transaction.label),
                    &mut edit,
                )
            },
            "begin_edit",
        )?;
        for command in &transaction.commands {
            if let Err(error) = NativeScene::record(edit, command) {
                // SAFETY: the edit is still ours and is dropped once.
                unsafe { sys::ovrig_edit_cancel(edit) };
                return Err(error);
            }
        }
        // SAFETY: commit takes the edit, whatever it returns.
        check(unsafe { sys::ovrig_edit_commit(edit) }, "commit")
    }

    fn apply_run(
        &mut self,
        transaction: &Transaction,
        labels: &[String],
        undone: usize,
    ) -> std::result::Result<(), (Option<usize>, Error)> {
        self.wrote();
        let alone = |error| (None, error);
        let mut edit = std::ptr::null_mut();
        // SAFETY: the label is borrowed for the call; edit is owned below.
        check(
            unsafe {
                sys::ovrig_scene_begin_edit(
                    self.raw,
                    sys::ovrig_str_t::borrowed(&transaction.label),
                    &mut edit,
                )
            },
            "begin_edit",
        )
        .map_err(alone)?;
        let names: Vec<_> = labels
            .iter()
            .map(|label| sys::ovrig_str_t::borrowed(label))
            .collect();
        let recorded = (transaction.commands.iter())
            .try_for_each(|command| NativeScene::record(edit, command))
            .and_then(|()| {
                let (n, undone) = (count(names.len(), "run")?, count(undone, "run")?);
                // SAFETY: names holds n entries, whose text outlives the call,
                // which copies it.
                check(
                    unsafe { sys::ovrig_edit_run(edit, names.as_ptr(), n, undone) },
                    "run",
                )
            });
        if let Err(error) = recorded {
            // SAFETY: the edit is still ours and is dropped once.
            unsafe { sys::ovrig_edit_cancel(edit) };
            return Err((None, error));
        }
        // SAFETY: commit takes the edit, whatever it returns.
        check(unsafe { sys::ovrig_edit_commit(edit) }, "commit").map_err(|error| {
            let mut bad = 0;
            // SAFETY: raw is live and bad is written to only on success.
            let known = unsafe { sys::ovrig_scene_run_refused(self.raw, &mut bad) };
            ((known == 0).then_some(bad as usize), error)
        })
    }

    fn authored(&self) -> u64 {
        self.authored
    }

    fn evaluate_later(&mut self) {
        // SAFETY: plain call on a live scene.
        unsafe { sys::ovrig_scene_evaluate_later(self.raw) };
    }

    fn hold_next(&mut self, values: &[(PathId, f64)]) -> Result<()> {
        let raw: Vec<_> = (values.iter())
            .map(|(id, value)| sys::ovrig_value_override_t {
                attribute: id.0,
                values: value,
                value_count: 1,
            })
            .collect();
        let n = count(raw.len(), "hold_next")?;
        // SAFETY: raw and the values it points into outlive the call; the
        // library copies them.
        check(
            unsafe { sys::ovrig_scene_hold_next(self.raw, raw.as_ptr(), n) },
            "hold_next",
        )?;
        self.overriding = !values.is_empty();
        Ok(())
    }

    fn compiling(&self) -> bool {
        self.compile_state() != sys::OVRIG_COMPILE_NONE
    }

    fn compile_done(&self) -> bool {
        self.compile_state() == sys::OVRIG_COMPILE_DONE
    }

    fn compiled(&mut self) -> Option<TakenBack> {
        let mut steps = 0;
        let mut why = sys::ovrig_str_t::borrowed("");
        // SAFETY: both outlive the call; the view is copied at once.
        let status = unsafe { sys::ovrig_scene_compiled(self.raw, &mut steps, &mut why) };
        (status == 0 && steps > 0).then(|| TakenBack {
            steps,
            // SAFETY: as above.
            why: unsafe { why.to_string_lossy() },
        })
    }

    fn compile(&mut self) {
        let mut started = false;
        // SAFETY: started outlives the call.
        unsafe { sys::ovrig_scene_compile(self.raw, &mut started) };
    }

    fn settle(&mut self, stop: &dyn Fn() -> bool) {
        self.compile();
        // Each of these rebuilds what a change notice marked stale; the
        // touch meshes evaluate the rigs on the way.
        let rest: [fn(&mut NativeScene); 9] = [
            |scene| {
                if let Some(mover) = scene.listed {
                    scene.shapes(mover);
                }
            },
            |scene| {
                for rig in scene.rigs() {
                    scene.movers(rig);
                }
            },
            // A ray makes the search tree of every drawn mesh, whatever it
            // meets: else the first hover or press does, 50 ms on a body.
            // Were a cast to pass by meshes it cannot meet, those would need
            // theirs made here.
            |scene| {
                scene.touch_cast([0.0; 3], [0.0, 0.0, 1.0]);
            },
            |scene| drop(scene.touch_regions()),
            |scene| drop(scene.anim_layers()),
            |scene| drop(scene.limbs()),
            |scene| drop(scene.pickers()),
            |scene| drop(scene.space_switches()),
            |scene| drop(scene.deformers()),
        ];
        for read in rest {
            if stop() {
                return;
            }
            read(self);
        }
        self.foresee(stop);
    }

    fn undo(&mut self) -> Result<()> {
        self.wrote();
        // SAFETY: plain call on a live scene.
        check(unsafe { sys::ovrig_scene_undo(self.raw) }, "undo")
    }

    fn redo(&mut self) -> Result<()> {
        self.wrote();
        // SAFETY: plain call on a live scene.
        check(unsafe { sys::ovrig_scene_redo(self.raw) }, "redo")
    }

    fn poll_changes(&mut self) -> Vec<Change> {
        let mut out = std::mem::take(&mut self.polled);
        out.extend(self.changes());
        out
    }

    fn frame_states(&self, range: TimeRange) -> Vec<FrameState> {
        let n = range.frame_count() as usize;
        let Ok(len) = u32::try_from(n) else {
            return vec![FrameState::Empty; n];
        };
        let mut raw = vec![0i32; n];
        // SAFETY: raw holds n states.
        let status = unsafe {
            sys::ovrig_scene_frame_states(self.raw, range.start, 1.0, raw.as_mut_ptr(), len)
        };
        if status != 0 {
            return vec![FrameState::Empty; n];
        }
        raw.into_iter().map(FrameState::from_raw).collect()
    }

    fn warm(&mut self, range: TimeRange, budget_ms: f64) -> u64 {
        let mut warmed = 0u64;
        // SAFETY: warmed outlives the call.
        unsafe {
            sys::ovrig_scene_warm(self.raw, range.start, range.end, budget_ms, &mut warmed);
        }
        warmed
    }

    fn warm_due(&self) -> bool {
        let mut due = 0u8;
        // SAFETY: due outlives the call.
        unsafe { sys::ovrig_scene_warm_due(self.raw, &mut due) == 0 && due != 0 }
    }

    fn prepare_warm(&mut self) {
        // SAFETY: plain call on a live scene.
        unsafe {
            sys::ovrig_scene_prepare_warm(self.raw);
        }
    }

    fn warm_cost(&self) -> f64 {
        let mut ms = 0.0;
        // SAFETY: ms outlives the call. Refused, it leaves that at nothing.
        unsafe {
            sys::ovrig_scene_warm_cost(self.raw, &mut ms);
        }
        ms
    }

    fn control_frame(&self, mover: PathId) -> Result<ControlFrame> {
        let mut frame = sys::ovrig_control_frame_t::default();
        // SAFETY: frame outlives the call.
        check(
            unsafe { sys::ovrig_scene_control_frame(self.raw, mover.0, &mut frame) },
            "control_frame",
        )?;
        Ok(ControlFrame {
            world: frame.world,
            channel_space: frame.channel_space,
            avars: Avars {
                translate: frame.translate,
                rotate: frame.rotate,
                scale: frame.scale,
                rspin: frame.rspin,
                order: rotation_order(frame.rotation_order),
                sign: frame.rotation_sign,
            },
        })
    }

    fn key_times(&self, prims: &[PathId]) -> Vec<f64> {
        let ids: Vec<u64> = prims.iter().map(|p| p.0).collect();
        let Ok(len) = u32::try_from(ids.len()) else {
            return Vec::new();
        };
        let mut times = vec![0.0; 64];
        loop {
            let capacity = u32::try_from(times.len()).unwrap_or(u32::MAX);
            let mut total = 0;
            // SAFETY: ids holds len ids and times holds capacity slots.
            let status = unsafe {
                sys::ovrig_scene_key_times(
                    self.raw,
                    ids.as_ptr(),
                    len,
                    times.as_mut_ptr(),
                    capacity,
                    &mut total,
                )
            };
            if status != 0 {
                return Vec::new();
            }
            if total <= capacity {
                times.truncate(total as usize);
                return times;
            }
            times.resize(total as usize, 0.0);
        }
    }

    fn set_overrides(&mut self, values: &[(PathId, Vec<f64>)]) -> Result<()> {
        self.set_overrides_keyed(values, f64::NAN)
    }

    fn set_overrides_keyed(&mut self, values: &[(PathId, Vec<f64>)], key_time: f64) -> Result<()> {
        self.overriding = !values.is_empty();
        let mut raw = Vec::with_capacity(values.len());
        for (id, v) in values {
            raw.push(sys::ovrig_value_override_t {
                attribute: id.0,
                values: v.as_ptr(),
                value_count: count(v.len(), "set_overrides")?,
            });
        }
        let n = count(raw.len(), "set_overrides")?;
        // SAFETY: raw and the vectors it points into outlive the call; the
        // library copies the values.
        check(
            unsafe { sys::ovrig_scene_set_overrides_keyed(self.raw, raw.as_ptr(), n, key_time) },
            "set_overrides",
        )
    }

    fn preview_curves(&mut self, edits: &[(PathId, CurveEdit)]) -> Result<()> {
        let mut raws: Vec<RawCurveOp<'_>> = edits.iter().map(|(_, e)| raw_curve_op(e)).collect();
        let mut ops = Vec::with_capacity(raws.len());
        for raw in &mut raws {
            ops.push(*raw.wired("preview_curves")?);
        }
        let attributes: Vec<u64> = edits.iter().map(|(id, _)| id.0).collect();
        let n = count(ops.len(), "preview_curves")?;
        // SAFETY: both arrays hold n entries, and the ops point into `raws`
        // and `edits`, which outlive the call; the library copies the curves.
        let status = unsafe {
            sys::ovrig_scene_preview_curves(self.raw, attributes.as_ptr(), ops.as_ptr(), n)
        };
        check(status, "preview_curves")?;
        self.previewing = !edits.is_empty();
        Ok(())
    }

    fn curve(&self, attribute: PathId) -> Option<CurveInfo> {
        let mut raw = sys::ovrig_curve_info_t::default();
        // SAFETY: raw is a valid out pointer for the call.
        if unsafe { sys::ovrig_scene_curve(self.raw, attribute.0, &mut raw) } != 0 {
            return None;
        }
        Some(CurveInfo {
            source: match raw.source {
                sys::OVRIG_CURVE_SAMPLES => CurveSource::Samples,
                sys::OVRIG_CURVE_SPLINE => CurveSource::Spline,
                _ => CurveSource::None,
            },
            key_count: raw.key_count,
            pre_extrapolation: extrapolation(raw.pre_extrapolation),
            post_extrapolation: extrapolation(raw.post_extrapolation),
            editable: raw.editable != 0,
            tangents: raw.tangents != 0,
            hermite: raw.hermite != 0,
        })
    }

    fn curve_keys(&self, attribute: PathId) -> Vec<Key> {
        filled(sys::ovrig_key_t::default(), |out, capacity, total| {
            // SAFETY: out holds capacity keys; total outlives the call.
            unsafe { sys::ovrig_scene_curve_keys(self.raw, attribute.0, out, capacity, total) }
        })
        .unwrap_or_default()
        .iter()
        .map(key_from)
        .collect()
    }

    fn curve_preview(
        &self,
        attribute: PathId,
        edit: &CurveEdit,
        start: f64,
        end: f64,
        count: u32,
    ) -> Option<(Vec<Key>, Vec<f64>)> {
        if !(2..=4096).contains(&count) {
            return None;
        }
        let mut raw = raw_curve_op(edit);
        let op = raw.wired("curve_preview").ok()?;
        let mut values = vec![f64::NAN; count as usize];
        // An insert adds a key; anything else leaves as many or fewer.
        let mut keys = vec![sys::ovrig_key_t::default(); 64];
        loop {
            let capacity = u32::try_from(keys.len()).unwrap_or(u32::MAX);
            let mut total = 0;
            // SAFETY: values holds count slots and keys holds capacity; op
            // and what it points to live in `raw` for the call.
            let status = unsafe {
                sys::ovrig_scene_curve_preview(
                    self.raw,
                    attribute.0,
                    op,
                    start,
                    end,
                    count,
                    values.as_mut_ptr(),
                    keys.as_mut_ptr(),
                    capacity,
                    &mut total,
                )
            };
            if status != 0 {
                return None;
            }
            if total <= capacity {
                keys.truncate(total as usize);
                return Some((keys.iter().map(key_from).collect(), values));
            }
            keys.resize(total as usize, sys::ovrig_key_t::default());
        }
    }

    fn curve_values(&self, attribute: PathId, start: f64, end: f64, count: u32) -> Vec<f64> {
        if !(2..=4096).contains(&count) {
            return Vec::new();
        }
        let mut values = vec![f64::NAN; count as usize];
        // SAFETY: values holds count slots.
        let status = unsafe {
            sys::ovrig_scene_curve_values(
                self.raw,
                attribute.0,
                start,
                end,
                count,
                values.as_mut_ptr(),
            )
        };
        if status != 0 {
            return Vec::new();
        }
        values
    }

    fn avar_source(&mut self, attribute: PathId) -> PathId {
        let mut source = attribute.0;
        // SAFETY: source is one writable id.
        let status = unsafe { sys::ovrig_scene_avar_source(self.raw, attribute.0, &mut source) };
        if status == 0 {
            PathId(source)
        } else {
            attribute
        }
    }

    fn attribute_value(&self, attribute: PathId) -> Option<Vec<f64>> {
        let mut values = vec![0.0; 16];
        loop {
            let capacity = u32::try_from(values.len()).unwrap_or(u32::MAX);
            let mut total = 0;
            // SAFETY: values holds capacity slots.
            let status = unsafe {
                sys::ovrig_scene_attribute_value(
                    self.raw,
                    attribute.0,
                    values.as_mut_ptr(),
                    capacity,
                    &mut total,
                )
            };
            if status != 0 {
                return None;
            }
            if total <= capacity {
                values.truncate(total as usize);
                return Some(values);
            }
            values.resize(total as usize, 0.0);
        }
    }

    fn limbs(&mut self) -> Vec<Limb> {
        filled(sys::ovrig_limb_t::default(), |out, capacity, total| {
            // SAFETY: out holds capacity limbs; total outlives the call.
            unsafe { sys::ovrig_scene_limbs(self.raw, out, capacity, total) }
        })
        .unwrap_or_default()
        .iter()
        .map(limb)
        .collect()
    }

    fn layer_tree(&mut self) -> Vec<LayerInfo> {
        let raws = filled(
            sys::ovrig_layer_info_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity layers; total outlives the call.
                unsafe { sys::ovrig_scene_layers(self.raw, out, capacity, total) }
            },
        )
        .unwrap_or_default();
        raws.iter()
            .map(|raw| LayerInfo {
                // SAFETY: the views stay valid until the next call into the
                // scene; they are copied here.
                identifier: unsafe { raw.identifier.to_string_lossy() },
                name: unsafe { raw.name.to_string_lossy() },
                parent: (raw.parent != u32::MAX).then_some(raw.parent as usize),
                depth: raw.depth,
                muted: raw.muted,
                hidden: raw.hidden,
                missing: raw.missing,
                dirty: raw.dirty,
                edit_target: raw.edit_target,
            })
            .collect()
    }

    fn file_layers(&mut self) -> Vec<FileLayer> {
        let raws = filled(
            sys::ovrig_file_layer_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity layers; total outlives the call.
                unsafe { sys::ovrig_scene_file_layers(self.raw, out, capacity, total) }
            },
        )
        .unwrap_or_default();
        raws.iter()
            .map(|raw| FileLayer {
                // SAFETY: the views stay valid until the next call into the
                // scene; they are copied here.
                path: unsafe { raw.path.to_string_lossy() },
                name: unsafe { raw.name.to_string_lossy() },
                dirty: raw.dirty,
                root: raw.root,
                writable: raw.writable,
            })
            .collect()
    }

    fn save_layers(&mut self, paths: &[String]) -> Result<()> {
        let views: Vec<sys::ovrig_str_t> = paths
            .iter()
            .map(|path| sys::ovrig_str_t::borrowed(path))
            .collect();
        let count = count(views.len(), "save_layers")?;
        // SAFETY: the views borrow `paths`, which outlives the call.
        check(
            unsafe { sys::ovrig_scene_save_layers(self.raw, views.as_ptr(), count) },
            "save_layers",
        )
    }

    fn revert_layers(&mut self, check_only: bool) -> Result<()> {
        // SAFETY: the scene is live.
        check(
            unsafe { sys::ovrig_scene_revert_layers(self.raw, check_only) },
            "revert_layers",
        )
    }

    fn root_assets(&mut self) -> RootAssets {
        let mut raw = sys::ovrig_root_assets_t::default();
        // SAFETY: raw outlives the call.
        if unsafe { sys::ovrig_scene_root_assets(self.raw, &mut raw) } != 0 {
            return RootAssets::default();
        }
        RootAssets {
            relative: raw.relative,
            unresolved: raw.unresolved,
        }
    }

    fn export_root(&mut self, to: &str, anchor: &str) -> Result<()> {
        // SAFETY: the strings are borrowed for the call.
        check(
            unsafe {
                sys::ovrig_scene_export_root(
                    self.raw,
                    sys::ovrig_str_t::borrowed(to),
                    sys::ovrig_str_t::borrowed(anchor),
                )
            },
            "export_root",
        )
    }

    fn adopt_root(&mut self, path: &str) -> Result<()> {
        self.wrote();
        // SAFETY: the string is borrowed for the call.
        check(
            unsafe { sys::ovrig_scene_adopt_root(self.raw, sys::ovrig_str_t::borrowed(path)) },
            "adopt_root",
        )
    }

    fn live_supported(&self) -> bool {
        // SAFETY: no arguments; reads a constant.
        unsafe { sys::ovrig_scene_live_supported() }
    }

    fn join_live(&mut self, join: &crate::LiveJoin) -> Result<()> {
        self.wrote();
        let raw = sys::ovrig_live_join_t {
            layer_uri: sys::ovrig_str_t::borrowed(&join.layer_uri),
            create: join.create,
            stand_in: join.stand_in,
            stand_in_without_curves: join.without_curves,
            timeout_ms: 0,
        };
        // SAFETY: raw borrows `join` for the call.
        let status = Status::from_raw(unsafe { sys::ovrig_scene_join_live(self.raw, &raw) });
        if status == Status::Ok {
            self.live = true;
            let mut info = sys::ovrig_live_info_t {
                joined: false,
                stand_in: false,
                carries_curves: false,
                identifier: sys::ovrig_str_t::borrowed(""),
                pending_jobs: 0,
            };
            // SAFETY: info outlives the call; its string is not read.
            unsafe { sys::ovrig_scene_live_info(self.raw, &mut info) };
            self.live_curves = info.carries_curves;
            return Ok(());
        }
        // The message is shown as it is: it already says what failed.
        // SAFETY: a view of a thread-local string, copied at once.
        let message = unsafe { sys::ovrig_scene_last_error().to_string_lossy() };
        Err(Error::new(status, message))
    }

    fn leave_live(&mut self) -> Result<()> {
        if !self.live {
            return Ok(());
        }
        self.wrote();
        self.live = false;
        // SAFETY: plain call on a live scene.
        check(
            unsafe { sys::ovrig_scene_leave_live(self.raw) },
            "leave_live",
        )
    }

    fn pump_live(&mut self) -> u32 {
        if !self.live {
            return 0;
        }
        let mut ran = 0;
        // SAFETY: ran outlives the call.
        unsafe { sys::ovrig_scene_pump_live(self.raw, &mut ran) };
        if ran > 0 {
            self.foreseen = Memo::default();
        }
        ran
    }

    fn live_joined(&self) -> bool {
        self.live
    }

    fn live_carries_curves(&self) -> bool {
        self.live && self.live_curves
    }

    fn set_layer_muted(&mut self, layer: u32, muted: bool) -> Result<()> {
        self.wrote();
        // SAFETY: plain value call on a live scene.
        check(
            unsafe { sys::ovrig_scene_set_layer_muted(self.raw, layer, muted) },
            "set_layer_muted",
        )
    }

    fn arcs(&mut self, prim: PathId) -> Vec<CompositionArc> {
        let raws = filled(sys::ovrig_arc_t::default(), |out, capacity, total| {
            // SAFETY: out holds capacity arcs; total outlives the call.
            unsafe { sys::ovrig_scene_arcs(self.raw, prim.0, out, capacity, total) }
        })
        .unwrap_or_default();
        raws.iter().map(arc).collect()
    }

    fn arc_targets(&mut self, asset: &str, class_only: bool) -> Result<Vec<String>> {
        let mut status = 0;
        let raws = filled(sys::ovrig_str_t::borrowed(""), |out, capacity, total| {
            // SAFETY: out holds capacity views; asset is borrowed for the
            // call; total outlives it.
            status = unsafe {
                sys::ovrig_scene_arc_targets(
                    self.raw,
                    sys::ovrig_str_t::borrowed(asset),
                    class_only,
                    out,
                    capacity,
                    total,
                )
            };
            status
        });
        match raws {
            // SAFETY: the views stay valid until the next call into the
            // scene; they are copied here.
            Some(raws) => Ok(raws
                .iter()
                .map(|r| unsafe { r.to_string_lossy() })
                .collect()),
            None => check(status, "arc_targets").map(|()| Vec::new()),
        }
    }

    fn prim_children(&mut self, parent: Option<PathId>) -> Vec<PrimInfo> {
        let parent = parent.map_or(PathId::INVALID.0, |p| p.0);
        let raws = filled(sys::ovrig_prim_info_t::default(), |out, capacity, total| {
            // SAFETY: out holds capacity prims; total outlives the call.
            unsafe { sys::ovrig_scene_prim_children(self.raw, parent, out, capacity, total) }
        })
        .unwrap_or_default();
        raws.iter().map(prim_info).collect()
    }

    fn prim_info(&mut self, prim: PathId) -> Option<PrimInfo> {
        let mut raw = sys::ovrig_prim_info_t::default();
        // SAFETY: raw outlives the call.
        let status = unsafe { sys::ovrig_scene_prim_info(self.raw, prim.0, &mut raw) };
        (status == 0).then(|| prim_info(&raw))
    }

    fn properties(&mut self, prim: PathId) -> Vec<PropertyInfo> {
        let raws = filled(
            sys::ovrig_property_info_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity properties; total outlives the
                // call.
                unsafe { sys::ovrig_scene_properties(self.raw, prim.0, out, capacity, total) }
            },
        )
        .unwrap_or_default();
        raws.iter().map(property_info).collect()
    }

    fn value_info(&mut self, attribute: PathId) -> Option<ValueInfo> {
        let mut raw = sys::ovrig_value_info_t::default();
        // SAFETY: raw is a valid out pointer for the call.
        if unsafe { sys::ovrig_scene_value_info(self.raw, attribute.0, &mut raw) } != 0 {
            return None;
        }
        Some(ValueInfo {
            stride: raw.stride,
            length: raw.length,
            array: raw.array,
            low: raw.has_low.then_some(raw.low),
            high: raw.has_high.then_some(raw.high),
            strict: raw.strict,
        })
    }

    fn value_texts(&mut self, attribute: PathId) -> Option<Vec<String>> {
        let raws = filled(empty_str(), |out, capacity, total| {
            // SAFETY: out holds capacity views; total outlives the call.
            unsafe { sys::ovrig_scene_value_texts(self.raw, attribute.0, out, capacity, total) }
        })?;
        // SAFETY: the views stay valid until the next call into the scene.
        Some(
            raws.iter()
                .map(|t| unsafe { t.to_string_lossy() })
                .collect(),
        )
    }

    fn value_choices(&mut self, attribute: PathId) -> Vec<String> {
        filled(empty_str(), |out, capacity, total| {
            // SAFETY: out holds capacity views; total outlives the call.
            unsafe { sys::ovrig_scene_value_choices(self.raw, attribute.0, out, capacity, total) }
        })
        .unwrap_or_default()
        .iter()
        // SAFETY: the views stay valid until the next call into the scene.
        .map(|t| unsafe { t.to_string_lossy() })
        .collect()
    }

    fn value_triples(&mut self, attribute: PathId) -> Option<Vec<f32>> {
        let mut total = 0;
        // SAFETY: no room is offered; total outlives the call.
        let status = unsafe {
            sys::ovrig_scene_value_triples(
                self.raw,
                attribute.0,
                std::ptr::null_mut(),
                0,
                &mut total,
            )
        };
        if status != 0 {
            return None;
        }
        let mut xyz = vec![0.0f32; total as usize * 3];
        // SAFETY: xyz holds three floats for each of total elements, and
        // nothing has written to the stage since they were counted.
        let status = unsafe {
            sys::ovrig_scene_value_triples(
                self.raw,
                attribute.0,
                xyz.as_mut_ptr(),
                total,
                &mut total,
            )
        };
        (status == 0).then_some(xyz)
    }

    fn prim_world(&mut self, prim: PathId, held: &[(PathId, Vec<f64>)]) -> Option<Matrix4> {
        let raw: Vec<sys::ovrig_value_override_t> = held
            .iter()
            .map(|(id, v)| sys::ovrig_value_override_t {
                attribute: id.0,
                values: v.as_ptr(),
                value_count: v.len() as u32,
            })
            .collect();
        let mut out = [0.0f64; 16];
        // SAFETY: raw and the vectors it points into outlive the call, and
        // out holds the sixteen doubles it writes.
        let status = unsafe {
            sys::ovrig_scene_prim_world(
                self.raw,
                prim.0,
                raw.as_ptr(),
                raw.len() as u32,
                out.as_mut_ptr(),
            )
        };
        (status == 0).then_some(out)
    }

    fn drawn_meshes(&mut self) -> Vec<PathId> {
        ids(|out, capacity, total| {
            // SAFETY: out holds capacity ids; total outlives the call.
            unsafe { sys::ovrig_scene_drawn_meshes(self.raw, out, capacity, total) }
        })
    }

    fn placed_prims(&mut self, prim: PathId) -> Vec<PathId> {
        ids(|out, capacity, total| {
            // SAFETY: out holds capacity ids; total outlives the call.
            unsafe { sys::ovrig_scene_placed_prims(self.raw, prim.0, out, capacity, total) }
        })
    }

    fn schema_properties(&mut self, prim: PathId) -> Vec<PathId> {
        filled(0u64, |out, capacity, total| {
            // SAFETY: out holds capacity ids; total outlives the call.
            unsafe { sys::ovrig_scene_schema_properties(self.raw, prim.0, out, capacity, total) }
        })
        .unwrap_or_default()
        .into_iter()
        .map(PathId)
        .collect()
    }

    fn property_links(&mut self, property: PathId) -> Vec<PathId> {
        filled(0u64, |out, capacity, total| {
            // SAFETY: out holds capacity ids; total outlives the call.
            unsafe { sys::ovrig_scene_property_links(self.raw, property.0, out, capacity, total) }
        })
        .unwrap_or_default()
        .into_iter()
        .map(PathId)
        .collect()
    }

    fn prim_types(&mut self) -> Vec<String> {
        filled(empty_str(), |out, capacity, total| {
            // SAFETY: out holds capacity views; total outlives the call.
            unsafe { sys::ovrig_scene_prim_types(self.raw, out, capacity, total) }
        })
        .unwrap_or_default()
        .iter()
        // SAFETY: the views stay valid until the next call into the scene.
        .map(|t| unsafe { t.to_string_lossy() })
        .collect()
    }

    fn opinions(&mut self, prim: PathId) -> Vec<Opinion> {
        let raws = filled(sys::ovrig_opinion_t::default(), |out, capacity, total| {
            // SAFETY: out holds capacity opinions; total outlives the call.
            unsafe { sys::ovrig_scene_opinions(self.raw, prim.0, out, capacity, total) }
        })
        .unwrap_or_default();
        raws.iter().map(opinion).collect()
    }

    fn opinion_stacks(&mut self, prim: PathId) -> Vec<StackOpinion> {
        let raws = filled(
            sys::ovrig_stack_opinion_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity opinions; total outlives the call.
                unsafe { sys::ovrig_scene_opinion_stacks(self.raw, prim.0, out, capacity, total) }
            },
        )
        .unwrap_or_default();
        raws.iter().map(stack_opinion).collect()
    }

    fn text_layers(&mut self) -> Vec<TextLayer> {
        let raws = filled(
            sys::ovrig_text_layer_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity layers; total outlives the call.
                unsafe { sys::ovrig_scene_text_layers(self.raw, out, capacity, total) }
            },
        )
        .unwrap_or_default();
        raws.iter()
            .map(|raw| TextLayer {
                // SAFETY: the views stay valid until the next call into the
                // scene; they are copied here.
                identifier: unsafe { raw.identifier.to_string_lossy() },
                name: unsafe { raw.name.to_string_lossy() },
                layer: (raw.layer != u32::MAX).then_some(raw.layer as usize),
                writable: raw.writable,
                session: raw.session,
                anonymous: raw.anonymous,
                local: raw.local,
                edit_target: raw.edit_target,
                dirty: raw.dirty,
                revision: raw.revision,
            })
            .collect()
    }

    fn flattened_text(&mut self) -> Result<String> {
        let mut view = sys::ovrig_str_t::borrowed("");
        // SAFETY: the out outlives the call.
        check(
            unsafe { sys::ovrig_scene_flattened_text(self.raw, &mut view) },
            "flattened_text",
        )?;
        // SAFETY: the text stays valid until the next call for it; it is
        // copied here.
        Ok(unsafe { view.to_string_lossy() })
    }

    fn layer_text(&mut self, layer: &str, locate: Option<&str>) -> Result<LayerText> {
        let mut view = sys::ovrig_str_t::borrowed("");
        let mut revision = 0;
        // SAFETY: the views borrow strings that outlive the call; the outs
        // outlive it.
        let raw = unsafe {
            sys::ovrig_scene_layer_text(
                self.raw,
                sys::ovrig_str_t::borrowed(layer),
                &mut view,
                &mut revision,
            )
        };
        check(raw, "layer_text")?;
        // SAFETY: the text stays valid until the next call for a layer's
        // text; it is copied here.
        let text = unsafe { view.to_string_lossy() };
        let located = locate.and_then(|spec| {
            let (mut line, mut column) = (0, 0);
            // SAFETY: as above.
            let raw = unsafe {
                sys::ovrig_scene_locate_spec(
                    self.raw,
                    sys::ovrig_str_t::borrowed(layer),
                    sys::ovrig_str_t::borrowed(spec),
                    &mut line,
                    &mut column,
                )
            };
            (raw == 0).then_some((line, column))
        });
        Ok(LayerText {
            text,
            revision,
            located,
        })
    }

    fn apply_layer_text(
        &mut self,
        layer: &str,
        text: &str,
        label: &str,
    ) -> std::result::Result<u32, TextError> {
        let mut result = sys::ovrig_text_result_t {
            changed: 0,
            line: 0,
            column: 0,
            message: sys::ovrig_str_t::borrowed(""),
        };
        // SAFETY: the views borrow strings that outlive the call; result
        // outlives it.
        let raw = unsafe {
            sys::ovrig_scene_apply_layer_text(
                self.raw,
                sys::ovrig_str_t::borrowed(layer),
                sys::ovrig_str_t::borrowed(text),
                sys::ovrig_str_t::borrowed(label),
                &mut result,
            )
        };
        match Status::from_raw(raw) {
            Status::Ok => {
                if result.changed > 0 {
                    self.wrote();
                }
                Ok(result.changed)
            }
            Status::InvalidArgument if result.message.size > 0 => Err(TextError {
                line: result.line,
                column: result.column,
                // SAFETY: the message stays valid until the next call; it
                // is copied here.
                message: unsafe { result.message.to_string_lossy() },
            }),
            _ => Err(TextError {
                line: 0,
                column: 0,
                message: last_error("apply_layer_text"),
            }),
        }
    }

    fn space_switches(&mut self) -> Vec<SpaceSwitch> {
        let raws = filled(
            sys::ovrig_space_switch_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity switches; total outlives the call.
                unsafe { sys::ovrig_scene_space_switches(self.raw, out, capacity, total) }
            },
        )
        .unwrap_or_default();
        raws.iter().map(space_switch).collect()
    }

    fn published_values(&mut self, property: PathId) -> Option<Vec<f64>> {
        filled(0.0f64, |out, capacity, total| {
            // SAFETY: out holds capacity doubles; total outlives the call.
            unsafe { sys::ovrig_scene_published_values(self.raw, property.0, out, capacity, total) }
        })
    }

    fn controls(&mut self, scope: PathId) -> Vec<PathId> {
        ids(|out, capacity, total| {
            // SAFETY: out holds capacity ids; total outlives the call.
            unsafe { sys::ovrig_scene_controls(self.raw, scope.0, out, capacity, total) }
        })
    }

    fn pose_channels(&mut self, prim: PathId, authored_only: bool) -> Vec<PathId> {
        ids(|out, capacity, total| {
            // SAFETY: as above.
            unsafe {
                sys::ovrig_scene_pose_channels(
                    self.raw,
                    prim.0,
                    authored_only,
                    out,
                    capacity,
                    total,
                )
            }
        })
    }

    fn channels(&mut self, prim: PathId) -> Vec<Channel> {
        let raws = filled(sys::ovrig_channel_t::default(), |out, capacity, total| {
            // SAFETY: out holds capacity channels; total outlives the call.
            unsafe { sys::ovrig_scene_channels(self.raw, prim.0, out, capacity, total) }
        })
        .unwrap_or_default();
        raws.iter().map(channel).collect()
    }

    fn control_drawn(&mut self, control: PathId) -> bool {
        self.controls_drawn(&[control])[0]
    }

    fn controls_drawn(&mut self, controls: &[PathId]) -> Vec<bool> {
        let ids: Vec<_> = controls.iter().map(|id| id.0).collect();
        let mut drawn = vec![0_u8; ids.len()];
        let count = u32::try_from(ids.len()).unwrap_or(0);
        // SAFETY: ids and drawn hold at least count entries and outlive the
        // call.
        let status = unsafe {
            sys::ovrig_scene_controls_drawn(self.raw, ids.as_ptr(), count, drawn.as_mut_ptr())
        };
        drawn.iter().map(|d| status == 0 && *d != 0).collect()
    }

    fn controls_visible(&mut self, scope: PathId) -> bool {
        let mut visible = false;
        // SAFETY: visible is a valid out pointer.
        let status = unsafe { sys::ovrig_scene_controls_visible(self.raw, scope.0, &mut visible) };
        status == 0 && visible
    }

    fn set_controls_visible(&mut self, scope: PathId, visible: bool) -> Result<()> {
        self.wrote();
        // SAFETY: plain call on a live scene.
        check(
            unsafe { sys::ovrig_scene_set_controls_visible(self.raw, scope.0, visible) },
            "set_controls_visible",
        )
    }

    fn touch_regions(&mut self) -> Vec<TouchRegion> {
        let raws = filled(
            sys::ovrig_touch_region_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity regions; total outlives the call.
                unsafe { sys::ovrig_scene_touch_regions(self.raw, out, capacity, total) }
            },
        )
        .unwrap_or_default();
        raws.iter()
            .map(|raw| TouchRegion {
                region: PathId(raw.region),
                mesh: PathId(raw.mesh),
                control: PathId(raw.control),
                color: Rgba::new(raw.color[0], raw.color[1], raw.color[2], raw.color[3]),
                hover: Rgba::new(raw.hover[0], raw.hover[1], raw.hover[2], 1.0),
                lead: Rgba::new(raw.lead[0], raw.lead[1], raw.lead[2], 1.0),
                selected: Rgba::new(raw.selected[0], raw.selected[1], raw.selected[2], 1.0),
            })
            .collect()
    }

    fn guide_lines(&mut self) -> Vec<GuideLine> {
        self.long.insert("guide_lines");
        self.wires().to_vec()
    }

    fn touch_meshes(&mut self) -> Vec<TouchMesh> {
        let raws = filled(
            sys::ovrig_touch_mesh_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity meshes; total outlives the call.
                unsafe { sys::ovrig_scene_touch_meshes(self.raw, out, capacity, total) }
            },
        )
        .unwrap_or_default();
        raws.iter()
            .map(|raw| TouchMesh {
                mesh: PathId(raw.mesh),
                lo: raw.lo,
                hi: raw.hi,
            })
            .collect()
    }

    fn bounds(&mut self) -> Option<(math::Vec3, math::Vec3)> {
        let mut bounds = sys::ovrig_bounds_t::default();
        // SAFETY: bounds is a valid out pointer that outlives the call.
        let status = unsafe { sys::ovrig_scene_bounds(self.raw, &mut bounds) };
        (status == 0).then_some((bounds.lo, bounds.hi))
    }

    fn touch_cast(&mut self, origin: math::Vec3, direction: math::Vec3) -> Option<TouchHit> {
        let mut hit = sys::ovrig_touch_hit_t::default();
        // SAFETY: origin and direction hold three doubles each and hit is a
        // valid out pointer; all outlive the call.
        let status = unsafe {
            sys::ovrig_scene_touch_cast(self.raw, origin.as_ptr(), direction.as_ptr(), &mut hit)
        };
        (status == 0).then_some(TouchHit {
            mesh: PathId(hit.mesh),
            region: PathId(hit.region),
            distance: hit.distance,
        })
    }

    fn mesh_cast(&mut self, origin: math::Vec3, direction: math::Vec3) -> Option<MeshHit> {
        let mut hit = sys::ovrig_mesh_hit_t::default();
        // SAFETY: origin and direction hold three doubles each and hit is a
        // valid out pointer; all outlive the call.
        let status = unsafe {
            sys::ovrig_scene_mesh_cast(self.raw, origin.as_ptr(), direction.as_ptr(), &mut hit)
        };
        (status == 0).then_some(MeshHit {
            mesh: PathId(hit.mesh),
            face: hit.face,
            point: hit.point,
            edge: hit.edge,
            position: hit.position,
            distance: hit.distance,
        })
    }

    fn weight_tree(&mut self, mover: PathId) -> Vec<WeightNode> {
        let empty = sys::ovrig_weight_node_t {
            prim: 0,
            parent: -1,
            depth: 0,
            kind: 0,
            flags: 0,
            type_name: empty_str(),
            mode: empty_str(),
            display: empty_str(),
            strength: 1.0,
            invert: 0.0,
            falloff_min: 0.0,
            falloff_max: 1.0,
            shape: [1.0; 3],
            value_count: 0,
            reserved: 0,
        };
        let raws = filled(empty, |out, capacity, total| {
            // SAFETY: out holds capacity nodes; total outlives the call.
            unsafe { sys::ovrig_scene_weight_tree(self.raw, mover.0, out, capacity, total) }
        })
        .unwrap_or_default();
        raws.iter()
            .map(|raw| {
                // SAFETY: the views live until the next call into the
                // scene; they are copied at once.
                let (type_name, mode, display) = unsafe {
                    (
                        raw.type_name.to_string_lossy(),
                        raw.mode.to_string_lossy(),
                        raw.display.to_string_lossy(),
                    )
                };
                let has = |flag: u32| raw.flags & flag != 0;
                WeightNode {
                    prim: PathId(raw.prim),
                    parent: usize::try_from(raw.parent).ok(),
                    depth: u32::try_from(raw.depth).unwrap_or(0),
                    kind: match raw.kind {
                        sys::OVRIG_WEIGHT_STATIC => WeightKind::Static,
                        sys::OVRIG_WEIGHT_SPHERE => WeightKind::Sphere,
                        sys::OVRIG_WEIGHT_PLANE => WeightKind::Plane,
                        sys::OVRIG_WEIGHT_CURVE => WeightKind::Curve,
                        sys::OVRIG_WEIGHT_DYNAMIC => WeightKind::Dynamic,
                        sys::OVRIG_WEIGHT_COMBINE => WeightKind::Combine,
                        _ => WeightKind::Other,
                    },
                    type_name,
                    mode,
                    display,
                    editable: has(sys::OVRIG_WEIGHT_EDITABLE),
                    volume: has(sys::OVRIG_WEIGHT_VOLUME),
                    strength_plain: has(sys::OVRIG_WEIGHT_STRENGTH),
                    falloff_plain: has(sys::OVRIG_WEIGHT_FALLOFF),
                    own_field: has(sys::OVRIG_WEIGHT_FIELD),
                    strength: raw.strength,
                    invert: raw.invert,
                    falloff_min: raw.falloff_min,
                    falloff_max: raw.falloff_max,
                    shape: raw.shape,
                    value_count: raw.value_count,
                }
            })
            .collect()
    }

    fn weight_field(&mut self, mover: PathId, node: Option<PathId>) -> Option<Vec<f32>> {
        let node = node.map_or(0, |n| n.0);
        filled(0.0f32, |out, capacity, total| {
            // SAFETY: out holds capacity floats; total outlives the call.
            unsafe { sys::ovrig_scene_weight_field(self.raw, mover.0, node, out, capacity, total) }
        })
    }

    fn sculpt_open(&mut self, target: &SculptTarget) -> Result<Box<dyn Sculpt>> {
        let desc = sculpt_desc(target)?;
        let mut raw = std::ptr::null_mut();
        // SAFETY: desc is borrowed for the call and raw outlives it.
        check(
            unsafe { sys::ovrig_scene_sculpt_open(self.raw, &desc, &mut raw) },
            "sculpt",
        )?;
        Ok(Box::new(NativeSculpt {
            raw,
            target: target.clone(),
            unposed: std::sync::OnceLock::new(),
        }))
    }

    fn sculpt_sync(&mut self, sculpt: &mut dyn Sculpt) -> Result<SculptNews> {
        let Some(own) = sculpt.as_any().downcast_mut::<NativeSculpt>() else {
            return Err(Error::new(
                Status::InvalidArgument,
                "sculpt: not a mesh of this scene's",
            ));
        };
        let mut changed = 0;
        // SAFETY: both objects are live, and `changed` outlives the call.
        check(
            unsafe { sys::ovrig_scene_sculpt_sync(self.raw, own.raw, &mut changed) },
            "sculpt",
        )?;
        Ok(SculptNews {
            moved: changed & sys::OVRIG_SCULPT_MOVED != 0,
            values: changed & sys::OVRIG_SCULPT_VALUES != 0,
        })
    }

    fn sculpt_result(&mut self) -> Option<SculptResult> {
        let mut raw = sys::ovrig_sculpt_result_t {
            touched: 0,
            skipped: 0,
            rebased: 0,
            max_error: 0.0,
            reason: empty_str(),
            unreached: std::ptr::null(),
            unreached_count: 0,
            spill: 0.0,
        };
        // SAFETY: raw outlives the call; the text is copied at once.
        let said = unsafe { sys::ovrig_scene_sculpt_result(self.raw, &mut raw) };
        (said == 0).then(|| SculptResult {
            touched: raw.touched,
            skipped: raw.skipped,
            rebased: raw.rebased,
            max_error: raw.max_error,
            // SAFETY: as above.
            reason: unsafe { raw.reason.to_string_lossy() },
            // SAFETY: as above.
            unreached: unsafe { lent(raw.unreached, raw.unreached_count as usize) }.to_vec(),
            spill: raw.spill,
        })
    }

    fn shapes_off(&mut self, shapes: &[PathId]) -> Result<Vec<(PathId, Vec<f64>)>> {
        let ids: Vec<u64> = shapes.iter().map(|s| s.0).collect();
        let count = count(ids.len(), "shapes_off")?;
        let empty = sys::ovrig_value_override_t {
            attribute: 0,
            values: std::ptr::null(),
            value_count: 0,
        };
        let mut total = 0;
        // SAFETY: ids holds count ids; total outlives the call.
        check(
            unsafe {
                let none = std::ptr::null_mut();
                sys::ovrig_scene_shapes_off(self.raw, ids.as_ptr(), count, none, 0, &mut total)
            },
            "shapes_off",
        )?;
        if total == 0 {
            return Ok(Vec::new());
        }
        let mut off = vec![empty; total as usize];
        // SAFETY: as above, and off holds total overrides.
        check(
            unsafe {
                let out = off.as_mut_ptr();
                sys::ovrig_scene_shapes_off(self.raw, ids.as_ptr(), count, out, total, &mut total)
            },
            "shapes_off",
        )?;
        // SAFETY: each value lives until the next call; it is copied here.
        let value = |o: &sys::ovrig_value_override_t| unsafe { *o.values };
        let held = off.iter().filter(|o| !o.values.is_null());
        Ok(held
            .map(|o| (PathId(o.attribute), vec![value(o)]))
            .collect())
    }

    fn shape_movers(&mut self, mesh: PathId) -> Vec<PathId> {
        filled(0, |out, capacity, total| {
            // SAFETY: out holds capacity ids; total outlives the call.
            unsafe { sys::ovrig_scene_shape_movers(self.raw, mesh.0, out, capacity, total) }
        })
        .unwrap_or_default()
        .into_iter()
        .map(PathId)
        .collect()
    }

    fn shapes_ahead(&mut self, mesh: PathId) -> Option<Box<dyn FnOnce() + Send>> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: a live scene; raw outlives the call.
        let given = unsafe { sys::ovrig_scene_shapes_ahead(self.raw, mesh.0, &mut raw) };
        (given == 0 && !raw.is_null()).then(|| NativeStanding(raw).finds())
    }

    fn shapes_copy(&mut self, of: Option<PathId>, milliseconds: f64) -> ShapesCopy {
        let of = of.map_or(0, |of| of.0);
        let mut state = 0;
        // SAFETY: a live scene; state outlives the call.
        let status =
            unsafe { sys::ovrig_scene_shapes_copy(self.raw, of, milliseconds, &mut state) };
        match state {
            _ if status != 0 => ShapesCopy::None,
            1 | 2 => ShapesCopy::Coming,
            3 => ShapesCopy::Refused,
            4 => ShapesCopy::Made,
            _ => ShapesCopy::None,
        }
    }

    fn sculpt_ahead(&mut self, mesh: PathId) -> Option<Box<dyn FnOnce() + Send>> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: a live scene; raw outlives the call.
        let given = unsafe { sys::ovrig_scene_sculpt_ahead(self.raw, mesh.0, &mut raw) };
        (given == 0 && !raw.is_null()).then(|| NativeStanding(raw).finds())
    }

    fn shapes_ready(&mut self) -> bool {
        let mut ready = true;
        // SAFETY: a live scene; ready outlives the call.
        unsafe { sys::ovrig_scene_shapes_ready(self.raw, &mut ready) };
        ready
    }

    fn shapes_done(&mut self) -> Option<Box<dyn FnOnce() + Send>> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: a live scene; raw outlives the call.
        let given = unsafe { sys::ovrig_scene_shapes_done(self.raw, &mut raw) };
        (given == 0 && !raw.is_null()).then(|| NativeStanding(raw).finds())
    }

    fn shapes(&mut self, mover: PathId) -> Vec<Shape> {
        self.listed = Some(mover);
        let empty = sys::ovrig_shape_t {
            prim: 0,
            weight_attr: 0,
            driver: 0,
            combined: std::ptr::null(),
            samples: std::ptr::null(),
            combined_count: 0,
            sample_count: 0,
            weight: 0.0,
            on: false,
            interpolator: 0,
            partner: 0,
        };
        let some = |id: u64| (id != 0).then_some(PathId(id));
        filled(empty, |out, capacity, total| {
            // SAFETY: out holds capacity shapes; total outlives the call.
            unsafe { sys::ovrig_scene_shapes(self.raw, mover.0, out, capacity, total) }
        })
        .unwrap_or_default()
        .into_iter()
        .map(|raw| {
            // SAFETY: the parts live until the next ovrig_scene_shapes; they
            // are copied at once.
            let (combined, samples) = unsafe {
                (
                    lent(raw.combined, raw.combined_count as usize),
                    lent(raw.samples, raw.sample_count as usize),
                )
            };
            let path = self.path_text(PathId(raw.prim)).unwrap_or_default();
            Shape {
                interpolator: some(raw.interpolator),
                partner: some(raw.partner),
                on: raw.on,
                prim: PathId(raw.prim),
                name: path.rsplit('/').next().unwrap_or_default().into(),
                weight: raw.weight,
                weight_attr: PathId(raw.weight_attr),
                driver: some(raw.driver),
                combined: combined.iter().map(|shape| PathId(*shape)).collect(),
                samples: samples
                    .iter()
                    .map(|sample| ShapeSample {
                        prim: PathId(sample.prim),
                        activation: sample.activation,
                    })
                    .collect(),
            }
        })
        .collect()
    }

    fn shape_result(&mut self) -> Option<ShapeResult> {
        let mut raw = sys::ovrig_shape_result_t {
            reason: empty_str(),
            prim: 0,
            pose: 0,
            most_changed: 0,
            largest_change: 0.0,
            weight: 0.0,
            item_count: 0,
            items: std::ptr::null(),
        };
        // SAFETY: raw outlives the call.
        let said = unsafe { sys::ovrig_scene_shape_result(self.raw, &mut raw) };
        let some = |id: u64| (id != 0).then_some(PathId(id));
        (said == 0).then(|| ShapeResult {
            // SAFETY: borrowed until the next commit; copied at once.
            reason: unsafe { raw.reason.to_string_lossy() },
            prim: some(raw.prim),
            pose: some(raw.pose),
            most_changed: some(raw.most_changed),
            largest_change: raw.largest_change,
            weight: raw.weight,
            // SAFETY: as above.
            items: unsafe { lent(raw.items, raw.item_count as usize) }
                .iter()
                .map(|one| ShapeItem {
                    of: PathId(one.of),
                    prim: some(one.prim),
                    // SAFETY: as above.
                    reason: unsafe { one.reason.to_string_lossy() },
                    touched: one.touched,
                    shared: some(one.shared),
                    // SAFETY: as above.
                    unmatched: unsafe { lent(one.unmatched, one.unmatched_count as usize) }
                        .to_vec(),
                })
                .collect(),
        })
    }

    fn skin_result(&mut self) -> Option<SkinResult> {
        let mut raw = sys::ovrig_skin_result_t {
            reason: empty_str(),
            items: std::ptr::null(),
            item_count: 0,
            touched: 0,
            unreached: std::ptr::null(),
            unreached_count: 0,
        };
        // SAFETY: raw outlives the call; what it lends lives until the next
        // commit, and is copied at once.
        unsafe {
            let said = sys::ovrig_scene_skin_result(self.raw, &mut raw);
            (said == 0).then(|| SkinResult {
                reason: raw.reason.to_string_lossy(),
                items: lent(raw.items, raw.item_count as usize)
                    .iter()
                    .map(|one| SkinItem {
                        influence: one.influence,
                        reason: one.reason.to_string_lossy(),
                        touched: one.touched,
                    })
                    .collect(),
                touched: raw.touched,
                unreached: lent(raw.unreached, raw.unreached_count as usize).to_vec(),
            })
        }
    }

    fn skin_clip(&mut self, mover: PathId, influences: &[u32]) -> Option<SkinClip> {
        let many = count(influences.len(), "influences").ok()?;
        let mut raw = NO_CLIP;
        // SAFETY: influences holds many entries and raw outlives the call;
        // what it lends lives until the next, and is copied at once.
        unsafe {
            let of = influences.as_ptr();
            let said = sys::ovrig_scene_skin_clip(self.raw, mover.0, of, many, &mut raw);
            (said == 0).then(|| SkinClip {
                influences: lent(raw.influences, raw.influence_count as usize).to_vec(),
                point_count: raw.mesh_points,
                points: lent(raw.points, raw.point_count as usize).to_vec(),
                weights: lent(
                    raw.weights,
                    raw.point_count as usize * raw.influence_count as usize,
                )
                .to_vec(),
            })
        }
    }

    fn pose_weights(&mut self, pose: PathId) -> Result<Vec<f32>> {
        let mut weights = vec![0.0; crate::POSE_STEPS];
        // SAFETY: weights has room for as many as are asked for.
        check(
            unsafe {
                sys::ovrig_scene_pose_weights(
                    self.raw,
                    pose.0,
                    weights.as_mut_ptr(),
                    crate::POSE_STEPS as u32,
                )
            },
            "pose",
        )?;
        Ok(weights)
    }

    fn pose_known(&mut self, pose: PathId) -> bool {
        let mut known = false;
        // SAFETY: known outlives the call.
        let asked = unsafe { sys::ovrig_scene_pose_known(self.raw, pose.0, &mut known) };
        check(asked, "pose").is_ok() && known
    }

    fn shape_deltas(&mut self, sample: PathId) -> Option<ShapeDeltas> {
        let mut raw = sys::ovrig_shape_deltas_t {
            points: std::ptr::null(),
            offsets: std::ptr::null(),
            count: 0,
        };
        // SAFETY: raw outlives the call; what it lends lives until the next,
        // and is copied at once.
        unsafe {
            let said = sys::ovrig_scene_shape_deltas(self.raw, sample.0, &mut raw);
            (said == 0).then(|| lent_deltas(&raw))
        }
    }

    fn pose_goal(&mut self, pose: PathId, amount: f64) -> Result<PoseGoal> {
        let mut raw = sys::ovrig_pose_goal_t {
            values: std::ptr::null(),
            refused: std::ptr::null(),
            value_count: 0,
            refused_count: 0,
            weight: 0.0,
            recorded_weight: 0.0,
        };
        // SAFETY: raw outlives the call; what it lends lives until the next,
        // and is copied at once.
        unsafe {
            check(
                sys::ovrig_scene_pose_goal(self.raw, pose.0, amount as f32, &mut raw),
                "pose",
            )?;
            Ok(PoseGoal {
                values: lent(raw.values, raw.value_count as usize)
                    .iter()
                    .map(|one| (PathId(one.attribute), one.value))
                    .collect(),
                refused: lent(raw.refused, raw.refused_count as usize)
                    .iter()
                    .map(|one| (PathId(one.attribute), one.reason.to_string_lossy()))
                    .collect(),
                weight: raw.weight,
                recorded_weight: raw.recorded_weight,
            })
        }
    }

    fn firing(&mut self, mesh: PathId, points: &[u32]) -> Vec<FiringShape> {
        let Ok(asked) = count(points.len(), "points") else {
            return Vec::new();
        };
        filled(
            sys::ovrig_firing_shape_t::default(),
            |out, capacity, total| {
                // SAFETY: points are borrowed for the call, out holds capacity
                // shapes and total outlives the call.
                unsafe {
                    sys::ovrig_scene_firing(
                        self.raw,
                        mesh.0,
                        points.as_ptr(),
                        asked,
                        out,
                        capacity,
                        total,
                    )
                }
            },
        )
        .unwrap_or_default()
        .into_iter()
        .map(|raw| FiringShape {
            shape: PathId(raw.shape),
            weight: raw.weight,
            pose: (raw.pose != 0).then_some(PathId(raw.pose)),
            offset: raw.offset,
        })
        .collect()
    }

    fn points_along(
        &mut self,
        mesh: PathId,
        face: u32,
        center: math::Vec3,
        radius: f64,
    ) -> SurfaceReach {
        let mut indices = vec![0u32; 1024];
        let mut distances = vec![0.0f32; 1024];
        let mut rim = vec![0.0f32; 256 * 6];
        loop {
            let capacity = u32::try_from(indices.len()).unwrap_or(u32::MAX);
            let rim_capacity = u32::try_from(rim.len() / 6).unwrap_or(u32::MAX);
            let (mut total, mut segments) = (0, 0);
            // SAFETY: center holds three doubles, the point outputs hold
            // capacity entries, rim holds six floats for each of
            // rim_capacity segments, and both counts outlive the call.
            let status = unsafe {
                sys::ovrig_scene_points_along(
                    self.raw,
                    mesh.0,
                    face,
                    center.as_ptr(),
                    radius,
                    indices.as_mut_ptr(),
                    distances.as_mut_ptr(),
                    capacity,
                    &mut total,
                    rim.as_mut_ptr(),
                    rim_capacity,
                    &mut segments,
                )
            };
            if status != 0 {
                return SurfaceReach::default();
            }
            if total <= capacity && segments <= rim_capacity {
                indices.truncate(total as usize);
                let end = |s: &[f32]| [f64::from(s[0]), f64::from(s[1]), f64::from(s[2])];
                return SurfaceReach {
                    points: indices.into_iter().zip(distances).collect(),
                    rim: rim
                        .chunks_exact(6)
                        .take(segments as usize)
                        .map(|s| [end(&s[..3]), end(&s[3..])])
                        .collect(),
                };
            }
            indices.resize(total.max(capacity) as usize, 0);
            distances.resize(total.max(capacity) as usize, 0.0);
            rim.resize(segments.max(rim_capacity) as usize * 6, 0.0);
        }
    }

    fn points_from(
        &mut self,
        mesh: PathId,
        sources: &[u32],
        radius: f64,
        along_surface: bool,
    ) -> Vec<(u32, f32)> {
        let count = u32::try_from(sources.len()).unwrap_or(u32::MAX);
        let mut indices = vec![0u32; 1024];
        let mut distances = vec![0.0f32; 1024];
        loop {
            let capacity = u32::try_from(indices.len()).unwrap_or(u32::MAX);
            let mut total = 0;
            // SAFETY: sources holds count entries, both outputs hold
            // capacity entries, and total outlives the call.
            let status = unsafe {
                sys::ovrig_scene_points_from(
                    self.raw,
                    mesh.0,
                    sources.as_ptr(),
                    count,
                    radius,
                    along_surface,
                    indices.as_mut_ptr(),
                    distances.as_mut_ptr(),
                    capacity,
                    &mut total,
                )
            };
            if status != 0 {
                return Vec::new();
            }
            if total <= capacity {
                indices.truncate(total as usize);
                return indices.into_iter().zip(distances).collect();
            }
            indices.resize(total as usize, 0);
            distances.resize(total as usize, 0.0);
        }
    }

    fn mesh_points(&mut self, mesh: PathId) -> Vec<[f32; 3]> {
        let mut xyz = vec![0.0f32; 3 * 1024];
        loop {
            let capacity = u32::try_from(xyz.len() / 3).unwrap_or(u32::MAX);
            let mut total = 0;
            // SAFETY: xyz holds three floats for each of capacity points
            // and total outlives the call.
            let status = unsafe {
                sys::ovrig_scene_mesh_points(
                    self.raw,
                    mesh.0,
                    xyz.as_mut_ptr(),
                    capacity,
                    &mut total,
                )
            };
            if status != 0 {
                return Vec::new();
            }
            if total <= capacity {
                return (0..total as usize)
                    .map(|i| [xyz[i * 3], xyz[i * 3 + 1], xyz[i * 3 + 2]])
                    .collect();
            }
            xyz.resize(total as usize * 3, 0.0);
        }
    }

    fn mesh_topology(&mut self, mesh: PathId) -> Option<MeshTopology> {
        let mut counts = vec![0u32; 1024];
        let mut indices = vec![0u32; 4096];
        loop {
            let face_capacity = u32::try_from(counts.len()).unwrap_or(u32::MAX);
            let index_capacity = u32::try_from(indices.len()).unwrap_or(u32::MAX);
            let (mut faces, mut total) = (0, 0);
            // SAFETY: counts holds face_capacity entries, indices holds
            // index_capacity, and both totals outlive the call.
            let status = unsafe {
                sys::ovrig_scene_mesh_topology(
                    self.raw,
                    mesh.0,
                    counts.as_mut_ptr(),
                    face_capacity,
                    &mut faces,
                    indices.as_mut_ptr(),
                    index_capacity,
                    &mut total,
                )
            };
            if status != 0 {
                return None;
            }
            if faces <= face_capacity && total <= index_capacity {
                counts.truncate(faces as usize);
                indices.truncate(total as usize);
                return Some(MeshTopology { counts, indices });
            }
            counts.resize(faces.max(face_capacity) as usize, 0);
            indices.resize(total.max(index_capacity) as usize, 0);
        }
    }

    fn mesh_st(&mut self, mesh: PathId, name: &str) -> (Vec<[f32; 2]>, bool) {
        let mut st = vec![[0.0f32; 2]; 4096];
        loop {
            let capacity = u32::try_from(st.len()).unwrap_or(u32::MAX);
            let (mut count, mut varies) = (0, false);
            // SAFETY: st holds capacity pairs; the name and what is answered
            // outlive the call.
            let status = unsafe {
                let out = st.as_mut_ptr().cast::<f32>();
                let name = sys::ovrig_str_t::borrowed(name);
                let (count, varies) = (&mut count, &mut varies);
                sys::ovrig_scene_mesh_st(self.raw, mesh.0, name, out, capacity, count, varies)
            };
            if status != 0 {
                return Default::default();
            }
            st.resize(count as usize, [0.0; 2]);
            if count <= capacity {
                return (st, varies);
            }
        }
    }

    fn picture(&self, file: &PictureFile, most: usize) -> Option<PictureJob> {
        let file = file.clone();
        Some(Box::new(move || read_picture(&file, most)))
    }

    fn mesh_materials(&mut self, mesh: PathId) -> MeshMaterials {
        let no_map = sys::ovrig_map_t {
            file: sys::ovrig_str_t::EMPTY,
            st: sys::ovrig_str_t::EMPTY,
            space: 0,
            channel: 4,
            wrap: [0; 2],
            scale: [1.0; 4],
            bias: [0.0; 4],
            place: [0.0; 6],
        };
        let empty = sys::ovrig_material_t {
            prim: 0,
            colour_from: 0,
            opacity_from: 0,
            colour: [0.0; 3],
            opacity: 1.0,
            has_colour: false,
            varies: false,
            is_eye: false,
            iris: [0.0; 2],
            pupil: [0.0; 2],
            threshold: 0.0,
            roughness: 0.5,
            metallic: 0.0,
            reserved: 0,
            colour_map: no_map,
            opacity_map: no_map,
            roughness_map: no_map,
            metallic_map: no_map,
        };
        let mut materials = vec![empty; 16];
        let mut faces = vec![0u32; self.face_room.max(4096)];
        loop {
            let capacity = u32::try_from(materials.len()).unwrap_or(u32::MAX);
            let face_capacity = u32::try_from(faces.len()).unwrap_or(u32::MAX);
            let (mut count, mut total) = (0, 0);
            // SAFETY: materials holds capacity entries, faces holds
            // face_capacity, and both totals outlive the call.
            let status = unsafe {
                sys::ovrig_scene_mesh_materials(
                    self.raw,
                    mesh.0,
                    materials.as_mut_ptr(),
                    capacity,
                    &mut count,
                    faces.as_mut_ptr(),
                    face_capacity,
                    &mut total,
                )
            };
            if status != 0 {
                return MeshMaterials::default();
            }
            if count <= capacity && total <= face_capacity {
                materials.truncate(count as usize);
                faces.truncate(total as usize);
                let material = |raw: &sys::ovrig_material_t| Material {
                    prim: PathId(raw.prim),
                    colour: raw.has_colour.then_some(raw.colour),
                    colour_from: PathId(raw.colour_from),
                    opacity: raw.opacity,
                    opacity_from: PathId(raw.opacity_from),
                    varies: raw.varies,
                    eye: raw.is_eye.then_some(EyeShape {
                        iris: raw.iris,
                        pupil: raw.pupil,
                    }),
                    threshold: raw.threshold,
                    roughness: raw.roughness,
                    metallic: raw.metallic,
                    colour_map: map_source(&raw.colour_map),
                    opacity_map: map_source(&raw.opacity_map),
                    roughness_map: map_source(&raw.roughness_map),
                    metallic_map: map_source(&raw.metallic_map),
                };
                return MeshMaterials {
                    materials: materials.iter().map(material).collect(),
                    faces,
                };
            }
            materials.resize(count.max(capacity) as usize, empty);
            faces.resize(total.max(face_capacity) as usize, 0);
            self.face_room = faces.len();
        }
    }

    fn mesh_ring(
        &mut self,
        mesh: PathId,
        element: SubsetElement,
        indices: &[i32],
        shrink: bool,
    ) -> Vec<i32> {
        let Some(element) = element_code(element) else {
            return indices.to_vec();
        };
        let count = u32::try_from(indices.len()).unwrap_or(u32::MAX);
        let mut out = vec![0i32; indices.len().max(1024) * 2];
        loop {
            let capacity = u32::try_from(out.len()).unwrap_or(u32::MAX);
            let mut total = 0;
            // SAFETY: indices holds count entries, out holds capacity
            // entries, and total outlives the call.
            let status = unsafe {
                sys::ovrig_scene_mesh_ring(
                    self.raw,
                    mesh.0,
                    element,
                    shrink,
                    indices.as_ptr(),
                    count,
                    out.as_mut_ptr(),
                    capacity,
                    &mut total,
                )
            };
            if status != 0 {
                return indices.to_vec();
            }
            if total <= capacity {
                out.truncate(total as usize);
                return out;
            }
            out.resize(total as usize, 0);
        }
    }

    fn mesh_mirror(
        &mut self,
        mesh: PathId,
        element: SubsetElement,
        axis: u32,
        indices: &[i32],
    ) -> (Vec<i32>, usize) {
        let none = (vec![-1; indices.len()], indices.len());
        let Some(element) = element_code(element) else {
            return none;
        };
        let count = u32::try_from(indices.len()).unwrap_or(u32::MAX);
        let mut images = vec![-1i32; indices.len()];
        let mut unmatched = 0;
        // SAFETY: indices and images hold count entries each, and
        // unmatched outlives the call.
        let status = unsafe {
            sys::ovrig_scene_mesh_mirror(
                self.raw,
                mesh.0,
                element,
                axis,
                indices.as_ptr(),
                count,
                images.as_mut_ptr(),
                &mut unmatched,
            )
        };
        if status != 0 {
            return none;
        }
        (images, unmatched as usize)
    }

    fn heat_layer(&mut self, mesh: PathId, per_face: bool) -> Option<(String, u32, u32)> {
        let mut text = empty_str();
        let (mut points, mut colors) = (0, 0);
        // SAFETY: text and the two counts are valid out pointers for the
        // call.
        let status = unsafe {
            sys::ovrig_scene_heat_layer(
                self.raw,
                mesh.0,
                per_face,
                &mut text,
                &mut points,
                &mut colors,
            )
        };
        if status != 0 || text.data.is_null() {
            return None;
        }
        // SAFETY: the view lives until the next heat_layer; copied at once.
        Some((unsafe { text.to_string_lossy() }, points, colors))
    }

    fn subsets(&mut self, mesh: PathId) -> Vec<Subset> {
        let empty = sys::ovrig_subset_t {
            prim: 0,
            name: empty_str(),
            element: sys::OVRIG_SUBSET_OTHER,
            family: empty_str(),
            family_type: empty_str(),
            problem: empty_str(),
            index_count: 0,
            reserved: 0,
        };
        filled(empty, |out, capacity, total| {
            // SAFETY: out holds capacity subsets; total outlives the call.
            unsafe { sys::ovrig_scene_subsets(self.raw, mesh.0, out, capacity, total) }
        })
        .unwrap_or_default()
        .into_iter()
        .map(|raw| {
            // SAFETY: the strings live until the next ovrig_scene_subsets;
            // copied at once.
            let text = |view: sys::ovrig_str_t| unsafe { view.to_string_lossy() };
            Subset {
                prim: PathId(raw.prim),
                name: text(raw.name),
                element: match raw.element {
                    sys::OVRIG_SUBSET_FACE => SubsetElement::Face,
                    sys::OVRIG_SUBSET_POINT => SubsetElement::Point,
                    sys::OVRIG_SUBSET_EDGE => SubsetElement::Edge,
                    _ => SubsetElement::Other,
                },
                family: text(raw.family),
                family_type: text(raw.family_type),
                problem: text(raw.problem),
                index_count: raw.index_count,
            }
        })
        .collect()
    }

    fn subset_indices(&mut self, subset: PathId) -> Vec<i32> {
        filled(0i32, |out, capacity, total| {
            // SAFETY: out holds capacity indices; total outlives the call.
            unsafe { sys::ovrig_scene_subset_indices(self.raw, subset.0, out, capacity, total) }
        })
        .unwrap_or_default()
    }

    fn skin_influences(&mut self, mover: PathId) -> Vec<PathId> {
        filled(0u64, |out, capacity, total| {
            // SAFETY: out holds capacity path ids; total outlives the call.
            unsafe { sys::ovrig_scene_skin_influences(self.raw, mover.0, out, capacity, total) }
        })
        .unwrap_or_default()
        .into_iter()
        .map(PathId)
        .collect()
    }

    fn skin_weights(&mut self, mover: PathId, influence: u32) -> Option<Vec<f32>> {
        filled(0.0f32, |out, capacity, total| {
            // SAFETY: out holds capacity floats; total outlives the call.
            unsafe {
                sys::ovrig_scene_skin_weights(self.raw, mover.0, influence, out, capacity, total)
            }
        })
    }

    fn skin_totals(&mut self, mover: PathId) -> Option<Vec<f32>> {
        self.skin_weights(mover, sys::OVRIG_SKIN_ALL_INFLUENCES)
    }

    fn skin_layout(&mut self, mover: PathId) -> Option<SkinLayout> {
        let mut raw = sys::ovrig_skin_layout_t {
            element_size: 0,
            point_count: 0,
            influence_count: 0,
            editable: false,
        };
        // SAFETY: raw is a valid out pointer for the call.
        let status = unsafe { sys::ovrig_scene_skin_layout(self.raw, mover.0, &mut raw) };
        (status == 0).then_some(SkinLayout {
            element_size: raw.element_size,
            point_count: raw.point_count,
            influence_count: raw.influence_count,
            editable: raw.editable,
        })
    }

    fn operator_types(&mut self) -> Vec<OperatorType> {
        let empty = sys::ovrig_operator_type_t {
            type_name: empty_str(),
            name: empty_str(),
            family: empty_str(),
            needs_wiring: false,
            capabilities: 0,
        };
        filled(empty, |out, capacity, total| {
            // SAFETY: out holds capacity types; total outlives the call.
            unsafe { sys::ovrig_scene_operator_types(self.raw, out, capacity, total) }
        })
        .unwrap_or_default()
        .iter()
        // SAFETY: the views stay valid until the next call into the scene.
        .map(|t| unsafe {
            OperatorType {
                type_name: t.type_name.to_string_lossy(),
                name: t.name.to_string_lossy(),
                family: t.family.to_string_lossy(),
                needs_wiring: t.needs_wiring,
                caps: OperatorCaps {
                    offered: t.capabilities & sys::OVRIG_OPERATOR_OFFERED != 0,
                    takes_weight: t.capabilities & sys::OVRIG_OPERATOR_TAKES_WEIGHT != 0,
                    has_shapes: t.capabilities & sys::OVRIG_OPERATOR_HAS_SHAPES != 0,
                    has_firing_poses: t.capabilities & sys::OVRIG_OPERATOR_HAS_FIRING_POSES != 0,
                    has_joint_weights: t.capabilities & sys::OVRIG_OPERATOR_HAS_JOINT_WEIGHTS != 0,
                },
            }
        })
        .collect()
    }

    fn touch_polygons(&mut self, region: PathId) -> Vec<Vec<math::Vec3>> {
        let (mut faces, mut points) = (0_u32, 0_u32);
        let mut counts: Vec<u32> = Vec::new();
        let mut xyz: Vec<f32> = Vec::new();
        // The first pass asks for the sizes, the second fills.
        for _ in 0..2 {
            counts.resize(faces as usize, 0);
            xyz.resize(points as usize * 3, 0.0);
            let (face_capacity, point_capacity) = (faces, points);
            // SAFETY: counts holds face_capacity entries and xyz
            // point_capacity triples; the totals outlive the call.
            let status = unsafe {
                sys::ovrig_scene_touch_polygons(
                    self.raw,
                    region.0,
                    counts.as_mut_ptr(),
                    face_capacity,
                    &mut faces,
                    xyz.as_mut_ptr(),
                    point_capacity,
                    &mut points,
                )
            };
            if status != 0 {
                return Vec::new();
            }
        }
        if counts.len() != faces as usize || xyz.len() != points as usize * 3 {
            return Vec::new();
        }
        let mut next = 0;
        let mut polygons = Vec::with_capacity(counts.len());
        for count in counts {
            let end = next + count as usize * 3;
            let Some(floats) = xyz.get(next..end) else {
                break;
            };
            polygons.push(
                floats
                    .chunks(3)
                    .map(|p| [p[0] as f64, p[1] as f64, p[2] as f64])
                    .collect(),
            );
            next = end;
        }
        polygons
    }

    fn touch_occluded(&mut self, eye: math::Vec3, points: &[math::Vec3]) -> Vec<bool> {
        let Ok(count) = u32::try_from(points.len()) else {
            return vec![false; points.len()];
        };
        let xyz: Vec<f64> = points.iter().flatten().copied().collect();
        let mut hidden = vec![0_u8; points.len()];
        // SAFETY: eye holds three doubles, xyz count triples and hidden
        // count bytes; all outlive the call.
        let status = unsafe {
            sys::ovrig_scene_touch_occluded(
                self.raw,
                eye.as_ptr(),
                xyz.as_ptr(),
                count,
                hidden.as_mut_ptr(),
            )
        };
        if status != 0 {
            return vec![false; points.len()];
        }
        hidden.iter().map(|h| *h != 0).collect()
    }

    fn touch_faces(&mut self, region: PathId) -> Vec<TouchFace> {
        let raws = filled(
            sys::ovrig_touch_face_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity faces; total outlives the call.
                unsafe { sys::ovrig_scene_touch_faces(self.raw, region.0, out, capacity, total) }
            },
        )
        .unwrap_or_default();
        let wide = |v: [f32; 3]| [v[0] as f64, v[1] as f64, v[2] as f64];
        raws.iter()
            .map(|raw| TouchFace {
                center: wide(raw.center),
                normal: wide(raw.normal),
            })
            .collect()
    }

    fn touch_outline(&mut self, region: PathId) -> Vec<(math::Vec3, math::Vec3)> {
        // Six floats a segment; capacity and total count segments.
        let raws = filled([0.0f32; 6], |out, capacity, total| {
            // SAFETY: out holds capacity segments of six floats, laid out
            // as the flat array the call fills; total outlives the call.
            unsafe {
                sys::ovrig_scene_touch_outline(self.raw, region.0, out.cast(), capacity, total)
            }
        })
        .unwrap_or_default();
        raws.iter()
            .map(|s| {
                (
                    [s[0] as f64, s[1] as f64, s[2] as f64],
                    [s[3] as f64, s[4] as f64, s[5] as f64],
                )
            })
            .collect()
    }

    fn anim_layers(&mut self) -> Vec<AnimLayer> {
        let raws = filled(
            sys::ovrig_anim_layer_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity layers; total outlives the call.
                unsafe { sys::ovrig_scene_anim_layers(self.raw, out, capacity, total) }
            },
        )
        .unwrap_or_default();
        raws.iter()
            .map(|raw| AnimLayer {
                layer: PathId(raw.layer),
                stack: PathId(raw.stack),
                rig: PathId(raw.rig),
                influence: raw.influence,
                keyed: raw.flags & sys::OVRIG_ANIM_LAYER_KEYED != 0,
                color: Rgba::new(raw.color[0], raw.color[1], raw.color[2], 1.0),
                blend: if raw.blend == sys::OVRIG_ANIM_BLEND_REPLACE {
                    AnimBlend::Replace
                } else {
                    AnimBlend::Combine
                },
                movers: raw.movers,
                mute: raw.mute != 0,
                solo: raw.solo != 0,
                lock: raw.lock != 0,
                active: raw.flags & sys::OVRIG_ANIM_LAYER_ACTIVE != 0,
            })
            .collect()
    }

    fn display_name(&self, prim: PathId) -> String {
        let mut text = empty_str();
        // SAFETY: the returned view lives until the next call; copied at once.
        let status = unsafe { sys::ovrig_scene_display_name(self.raw, prim.0, &mut text) };
        if check(status, "display_name").is_err() {
            return String::new();
        }
        unsafe { text.to_string_lossy() }
    }

    fn anim_layer_movers(&mut self, layer: PathId) -> Vec<PathId> {
        filled(0u64, |out, capacity, total| {
            // SAFETY: out holds capacity path ids; total outlives the call.
            unsafe { sys::ovrig_scene_anim_layer_movers(self.raw, layer.0, out, capacity, total) }
        })
        .unwrap_or_default()
        .into_iter()
        .map(PathId)
        .collect()
    }

    fn pose_interpolators(&mut self) -> Vec<PoseInterpolator> {
        self.long("pose_interpolators", asked(&[]), |s| {
            s.read_pose_interpolators()
        })
    }

    /// What a tool asked once is read again after each edit. No tool has
    /// asked yet.
    fn read_first(&mut self) {
        let long = self.long.clone();
        self.guide_lines();
        for of in self.pose_interpolators() {
            self.interpolator_poses(of.interpolator);
            self.pose_readers(of.interpolator);
        }
        self.long = long;
    }

    fn interpolator_poses(&mut self, interpolator: PathId) -> Vec<Pose> {
        self.long("interpolator_poses", asked(&[&interpolator]), |s| {
            s.read_interpolator_poses(interpolator)
        })
    }

    fn exec_stack(&mut self, rig: PathId) -> Vec<ExecOp> {
        self.long("exec_stack", asked(&[&rig]), |s| s.read_exec_stack(rig))
    }

    fn profile(&mut self, rig: PathId, samples: u32) -> Result<ProfileReport> {
        let mut raw = sys::ovrig_profile_summary_t::default();
        // SAFETY: raw outlives the call.
        check(
            unsafe { sys::ovrig_scene_profile(self.raw, rig.0, samples, &mut raw) },
            "profile",
        )?;
        let scopes = filled(
            sys::ovrig_profile_scope_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity entries; total outlives the call.
                unsafe { sys::ovrig_scene_profile_scopes(self.raw, rig.0, out, capacity, total) }
            },
        )
        .unwrap_or_default()
        .iter()
        .map(|row| ProfileScope {
            // SAFETY: the views are valid until the next measurement, and are
            // copied here.
            name: unsafe { row.name.to_string_lossy() },
            // SAFETY: as above.
            category: unsafe { row.category.to_string_lossy() },
            count: row.count,
            total_ms: row.total_ms,
            max_ms: row.max_ms,
        })
        .collect();
        let ops = filled(
            sys::ovrig_profile_op_t::default(),
            |out, capacity, total| {
                // SAFETY: out holds capacity entries; total outlives the call.
                unsafe { sys::ovrig_scene_profile_ops(self.raw, rig.0, out, capacity, total) }
            },
        )
        .unwrap_or_default()
        .iter()
        .map(|row| ProfileOp {
            prim: (row.prim != 0).then_some(PathId(row.prim)),
            // SAFETY: the views are valid until the next measurement, and are
            // copied here.
            label: unsafe { row.label.to_string_lossy() },
            // SAFETY: as above.
            domain: unsafe { row.domain.to_string_lossy() },
            runs: row.runs,
            mean_ms: row.mean_ms,
            max_ms: row.max_ms,
        })
        .collect();
        self.profile_serial += 1;
        let report = ProfileReport {
            rig,
            serial: self.profile_serial,
            samples: raw.samples,
            op_count: raw.op_count,
            longest_path: raw.longest_path,
            cluster_count: raw.cluster_count,
            thread_count: raw.thread_count,
            replay: ovrig_types::Timing {
                best_ms: raw.replay_best_ms,
                median_ms: raw.replay_median_ms,
                worst_ms: raw.replay_worst_ms,
            },
            scrub: ovrig_types::Timing {
                best_ms: raw.scrub_best_ms,
                median_ms: raw.scrub_median_ms,
                worst_ms: raw.scrub_worst_ms,
            },
            scopes,
            ops,
        };
        self.profiles.insert(rig, report.clone());
        Ok(report)
    }

    fn last_profile(&self, rig: PathId) -> Option<&ProfileReport> {
        self.profiles.get(&rig)
    }

    fn write_profile_trace(&mut self, rig: PathId, path: &str) -> Result<()> {
        // SAFETY: the path is borrowed for the call; the library copies it.
        check(
            unsafe {
                sys::ovrig_scene_profile_write_trace(
                    self.raw,
                    rig.0,
                    sys::ovrig_str_t::borrowed(path),
                )
            },
            "write_profile_trace",
        )
    }

    fn pose_readers(&mut self, interpolator: PathId) -> Vec<PoseReader> {
        self.long("pose_readers", asked(&[&interpolator]), |s| {
            s.read_pose_readers(interpolator)
        })
    }

    fn deformers(&mut self) -> Vec<Deformer> {
        let raws = filled(sys::ovrig_deformer_t::default(), |out, capacity, total| {
            // SAFETY: out holds capacity deformers; total outlives the call.
            unsafe { sys::ovrig_scene_deformers(self.raw, out, capacity, total) }
        })
        .unwrap_or_default();
        raws.iter().map(deformer).collect()
    }

    fn set_deformers_enabled(&mut self, toggles: &[(PathId, bool)]) -> Result<()> {
        self.wrote();
        let movers: Vec<sys::ovrig_path_id_t> = toggles.iter().map(|(m, _)| m.0).collect();
        let enabled: Vec<bool> = toggles.iter().map(|(_, on)| *on).collect();
        // SAFETY: both arrays hold count entries and outlive the call.
        check(
            unsafe {
                sys::ovrig_scene_set_deformers_enabled(
                    self.raw,
                    movers.as_ptr(),
                    enabled.as_ptr(),
                    toggles.len() as u32,
                )
            },
            "set_deformers_enabled",
        )
    }

    fn reset_deformers(&mut self) -> Result<()> {
        self.wrote();
        // SAFETY: plain call on a live scene.
        check(
            unsafe { sys::ovrig_scene_reset_deformers(self.raw) },
            "reset_deformers",
        )
    }

    fn pickers(&mut self) -> Vec<Picker> {
        let mut n = 0;
        // SAFETY: n is a valid out pointer.
        if unsafe { sys::ovrig_scene_picker_count(self.raw, &mut n) } != 0 {
            return Vec::new();
        }
        let mut pickers = Vec::with_capacity(n as usize);
        for i in 0..n {
            // SAFETY: the record is plain data the library fills in.
            let mut info: sys::ovrig_picker_info_t = unsafe { std::mem::zeroed() };
            // SAFETY: info is a valid out pointer.
            if unsafe { sys::ovrig_scene_picker_info(self.raw, i, &mut info) } != 0 {
                continue;
            }
            let mut picker = Picker {
                prim: PathId(info.prim),
                rig: PathId(info.rig),
                // SAFETY: the label stays valid until the next scene call.
                label: unsafe { info.label.to_string_lossy() },
                ..Picker::default()
            };
            for p in 0..info.panel_count {
                // SAFETY: as above.
                let mut panel: sys::ovrig_picker_panel_t = unsafe { std::mem::zeroed() };
                // SAFETY: panel is a valid out pointer.
                if unsafe { sys::ovrig_scene_picker_panel(self.raw, i, p, &mut panel) } == 0 {
                    picker.panels.push(PickerPanel {
                        prim: PathId(panel.prim),
                        // SAFETY: the label stays valid until the next scene call.
                        label: unsafe { panel.label.to_string_lossy() },
                        size: Vec2::new(panel.size[0], panel.size[1]),
                        background: panel.background,
                    });
                }
            }
            for b in 0..info.button_count {
                // SAFETY: as above.
                let mut button: sys::ovrig_picker_button_t = unsafe { std::mem::zeroed() };
                // SAFETY: button is a valid out pointer.
                if unsafe { sys::ovrig_scene_picker_button(self.raw, i, b, &mut button) } == 0 {
                    picker.buttons.push(button_from(&button));
                }
            }
            pickers.push(picker);
        }
        pickers
    }
}
