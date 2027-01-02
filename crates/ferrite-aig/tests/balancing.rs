//! Balancing keeps all functions.

use ferrite_aig::{Aig, Network, NetworkPort, balance};
use ferrite_ir::Direction;

/// Regression: a gate that nothing reads made the node below it dissolve, although an output read
/// that node. Sweeping leaves such gates behind.
#[test]
fn gates_without_readers_do_not_matter() {
    let mut aig = Aig::default();
    let (a, b, c) = (aig.add_input(), aig.add_input(), aig.add_input());
    let used = aig.and(a, b);
    aig.and(used, c);
    let port = |name: &str, direction, bits: &[_]| NetworkPort {
        name: name.into(),
        direction,
        offset: 0,
        ascending: false,
        bits: bits.to_vec(),
    };
    let ports =
        vec![port("i", Direction::Input, &[a, b, c]), port("o", Direction::Output, &[used])];
    let network = Network { name: "t".into(), aig, ports, flops: Vec::new(), blocks: Vec::new() };
    let balanced = balance(&network);
    let values = balanced.aig.simulate(&[0b1100, 0b1010, 0]);
    assert_eq!(Aig::value(&values, balanced.ports[1].bits[0]), 0b1000);
}
