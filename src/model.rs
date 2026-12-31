//! Weights of the scorer. Made by bench/train.mjs of version 1 from recorded tasks (Mind2Web, CC BY 4.0).

use crate::rank::{FACTS, Fact};

/// How much each fact counts, in the order of `rank::Fact`.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub w: [f64; FACTS],
}

impl Model {
    /// The same model, but this fact counts nothing.
    pub fn without(&self, fact: Fact) -> Self {
        let mut m = self.clone();
        m.w[fact as usize] = 0.0;
        m
    }
}

/// What is not in this list counts nothing.
const WEIGHTS: [(Fact, f64); 59] = [
    (Fact::NameInGoal, 2.238),
    (Fact::GoalInName, 0.578),
    (Fact::Phrase, 0.468),
    (Fact::AroundInGoal, 2.446),
    (Fact::HintInGoal, 0.301),
    (Fact::OptionInGoal, 0.97),
    (Fact::ValueInGoal, -2.197),
    (Fact::NameInLook, 1.313),
    (Fact::LookInName, 1.085),
    (Fact::AroundInLook, 1.138),
    (Fact::HintInLook, 0.479),
    (Fact::LookRole, 0.615),
    (Fact::Typed, 1.853),
    (Fact::Field, 1.265),
    (Fact::Pick, 1.317),
    (Fact::Button, 0.352),
    (Fact::Link, -0.504),
    (Fact::Tick, 0.843),
    (Fact::Opt, 0.12),
    (Fact::Tab, 0.523),
    (Fact::Clickable, -0.308),
    (Fact::Text, -1.673),
    (Fact::Heading, -1.955),
    (Fact::OnTop, 0.482),
    (Fact::BehindTop, -0.482),
    (Fact::Form, -0.235),
    (Fact::Search, -0.698),
    (Fact::Main, -0.393),
    (Fact::Nav, -0.29),
    (Fact::Banner, -0.661),
    (Fact::Aside, -0.594),
    (Fact::Footer, -0.642),
    (Fact::Order, 0.502),
    (Fact::FirstScreen, 0.574),
    (Fact::FarDown, -2.768),
    (Fact::Short, 0.255),
    (Fact::Long, -0.668),
    (Fact::NoName, 0.292),
    (Fact::Twins, -0.694),
    (Fact::Filled, 0.207),
    (Fact::Done, -1.275),
    (Fact::Go, 0.808),
    (Fact::GoAfterField, 0.678),
    (Fact::Used, -0.008),
    (Fact::NearLast, 0.12),
    (Fact::AfterLast, 2.157),
    (Fact::SameBox, 0.215),
    (Fact::Fresh, 1.608),
    (Fact::FreshOpt, 0.582),
    (Fact::FreshAfterField, -0.01),
    (Fact::InItem, -0.677),
    (Fact::Nested, -0.228),
    (Fact::Home, -0.01),
    (Fact::Number, 0.532),
    (Fact::NextField, 0.374),
    (Fact::EmptyField, 1.065),
    (Fact::Crowd, -0.016),
    (Fact::MenuCrowd, -1.11),
    (Fact::Known, 1.153),
];

/// The model that comes with Pacenote
pub const MODEL: Model = {
    let mut w = [0.0; FACTS];
    let mut k = 0;
    while k < WEIGHTS.len() {
        w[WEIGHTS[k].0 as usize] = WEIGHTS[k].1;
        k += 1;
    }
    Model { w }
};
