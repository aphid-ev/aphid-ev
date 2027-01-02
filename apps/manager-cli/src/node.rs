//! How the commands read and name the ECUs.

use boot_protocol::NodeId;

pub fn parse_node(text: &str) -> Result<NodeId, &'static str> {
    text.parse()
        .ok()
        .and_then(NodeId::new)
        .filter(|node| *node != NodeId::PROGRAMMER)
        .ok_or("node IDs run from 0 to 14")
}

/// Such as "node 3 (Display)".
pub fn describe(node: NodeId) -> String {
    let id = node.get();
    match node.role() {
        Some(role) => format!("node {id} ({role})"),
        None => format!("node {id}"),
    }
}
