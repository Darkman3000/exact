use crate::kinds::control_kind;
use exact_core_plan::node_bindings;
use exact_core_plan::presentation;
pub use exact_core_plan::presentation::has_gesture;
use exact_plan::{BindingKind, EventKind, Plan};
use exact_schema::{ControlKind, NodeType};

pub(crate) fn needs_gesture_readers(plan: &Plan) -> bool {
    needs_gesture_bridge(plan) || presentation::hears_pan(plan)
}

/// A named drag handle needs the bridge even when it has no gesture program of its own.
pub fn needs_gesture_bridge(plan: &Plan) -> bool {
    use exact_schema::PropId::{self, HeightDragFor, ReorderFor, ReorderGroup, TransformDragFor};
    plan.nodes
        .iter()
        .any(|node| presentation::may_have_gesture(plan, &node))
        || plan
            .handlers
            .iter()
            .any(|h| h.event == EventKind::Reorderdrop)
        || plan.bindings.iter().any(|b| {
            b.kind == BindingKind::Prop
                && matches!(
                    PropId::from_wire(b.id),
                    Some(ReorderFor | ReorderGroup | TransformDragFor | HeightDragFor)
                )
        })
}

pub fn has_cue_source(plan: &Plan) -> bool {
    exact_core_plan::haptic_commands_required(plan)
        || press_haptics(plan)
        || needs_gesture_bridge(plan)
}

pub fn press_haptics(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| {
        node_bindings(plan, &node).any(|b| exact_core_plan::active_press_cue(plan, &b))
            && (matches!(
                NodeType::from_wire(node.node_type),
                Some(NodeType::TextInput | NodeType::Pressable)
            ) || (node.node_type == NodeType::Control as u8
                && matches!(
                    control_kind(plan, &node),
                    Some(ControlKind::Button | ControlKind::Select)
                ))
                || exact_core_plan::has_press_action(plan, &node))
    })
}
