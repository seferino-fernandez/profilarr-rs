//! Every operation's spec, collected through the visitor.

use crate::{Operation, Spec, Visitor, visit};

/// Every operation's spec, in [`visit`] order.
pub(super) fn specs() -> Vec<Spec> {
    struct Specs(Vec<Spec>);
    impl Visitor for Specs {
        fn operation<O: Operation>(&mut self) {
            self.0.push(O::SPEC);
        }
    }
    let mut specs = Specs(Vec::new());
    visit(&mut specs);
    specs.0
}
