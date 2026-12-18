import ael
import ael.impl
import ael.ref

ael.Component("protocol") {
    title = "PIW decision transport"
    statement = "Read the pending request and submit by identity through the existing answer state machine."
}
impl.Bind(ref.component("protocol")) {
    owns = [impl.glob("src/piw/**")]
    code = [impl.symbol("gate_from"), impl.symbol("answer_request"), impl.symbol("PiwMirror::gate"), impl.symbol("PiwClient::content")]
    verified_by = [impl.symbol("answer_request_decision_plain_and_with_input_and_checkpoint"), impl.symbol("gate_from_decision_falls_back_to_workflow_node_when_contract_is_artifact")]
}

ael.Component("modal") {
    title = "Modal integration"
    statement = "The integrator routes input, connects detail and preserves native flow confirmation."
    uses = [ref.component("protocol")]
}
impl.Bind(ref.component("modal")) {
    owns = [impl.glob("src/views/**"), impl.glob("src/acpx/**"), impl.glob("src/app/**")]
    code = [impl.symbol("AcpxModalState::answer_mirror_gate"), impl.symbol("AcpxModalState::poll_answerers"), impl.symbol("RunViewState::push_gate_children"), impl.symbol("RunViewState::render_gate_confirm"), impl.symbol("gate_choices"), impl.symbol("DetailPanel::render")]
    verified_by = [impl.symbol("gate_choices_confirmation_flow"), impl.symbol("answer_target_is_parsed_and_routed_not_launched")]
}

ael.Component("server") {
    title = "Pi Workflows"
    statement = "Defines the decision and presentation shape."
}
impl.Bind(ref.component("server")) {
    owns = [impl.glob("server/**")]
}
ael.Component("examples") {
    title = "Reference clients"
    statement = "AA produces presentation blocks and the piw viewer renders them. Both are examples only."
    uses = [ref.component("server")]
}
impl.Bind(ref.component("examples")) {
    owns = [impl.glob("aa/**"), impl.glob("viewer/**")]
}
