//! Offline CFR+ (external-sampling MCCFR) trainer for PBS-1's compact
//! heads-up preflop blueprint. Writes the JSON artifact embedded by the bot.
//!
//! Usage:
//!   cargo run --release -p pbs-1 --example train_preflop_blueprint -- \
//!     --iterations 2000000 --equity-samples 80 --seed 12345 \
//!     --output bots/pbs-1/assets/preflop_blueprint.json

use pbs_1::card::{eval_holdem, FULL_DECK};
use pbs_1::ranges::{
    all_combos, class_combos, class_from_index, class_index, combo_count, HandClass,
};
use pbs_1::rng::Rng;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::Path;

const HAND_CLASSES: usize = 169;
const START_CONTRIB: [f64; 2] = [0.5, 1.0];

// Tree node ids:
// 0 sb_open [fold, call(1bb), raise(2.5bb)]
// 1 bb_vs_limp [check, raise(3.5bb)]
// 2 sb_vs_limp_raise [fold, call(3.5bb), raise(9bb)]
// 6 bb_vs_limp_3bet [fold, call(9bb)]
// 3 bb_vs_raise [fold, call(2.5bb), raise(8bb)]
// 4 sb_vs_3bet [fold, call(8bb), raise(20bb)]
// 5 bb_vs_4bet [fold, call(20bb)]

#[derive(Clone, Copy)]
enum Next {
    Decision(usize),
    Showdown,
    Fold,
}

#[derive(Clone, Copy)]
struct ActionDef {
    total: f64,
    next: Next,
}

fn actor_of(node: usize) -> usize {
    match node {
        0 | 2 | 4 => 0,
        1 | 3 | 5 | 6 => 1,
        _ => unreachable!("bad node"),
    }
}

fn actions_of(node: usize) -> &'static [ActionDef] {
    match node {
        0 => &[
            ActionDef {
                total: 0.5,
                next: Next::Fold,
            },
            ActionDef {
                total: 1.0,
                next: Next::Decision(1),
            },
            ActionDef {
                total: 2.5,
                next: Next::Decision(3),
            },
        ],
        1 => &[
            ActionDef {
                total: 1.0,
                next: Next::Showdown,
            },
            ActionDef {
                total: 3.5,
                next: Next::Decision(2),
            },
        ],
        2 => &[
            ActionDef {
                total: 1.0,
                next: Next::Fold,
            },
            ActionDef {
                total: 3.5,
                next: Next::Showdown,
            },
            ActionDef {
                total: 9.0,
                next: Next::Decision(6),
            },
        ],
        6 => &[
            ActionDef {
                total: 3.5,
                next: Next::Fold,
            },
            ActionDef {
                total: 9.0,
                next: Next::Showdown,
            },
        ],
        3 => &[
            ActionDef {
                total: 1.0,
                next: Next::Fold,
            },
            ActionDef {
                total: 2.5,
                next: Next::Showdown,
            },
            ActionDef {
                total: 8.0,
                next: Next::Decision(4),
            },
        ],
        4 => &[
            ActionDef {
                total: 2.5,
                next: Next::Fold,
            },
            ActionDef {
                total: 8.0,
                next: Next::Showdown,
            },
            ActionDef {
                total: 20.0,
                next: Next::Decision(5),
            },
        ],
        5 => &[
            ActionDef {
                total: 8.0,
                next: Next::Fold,
            },
            ActionDef {
                total: 20.0,
                next: Next::Showdown,
            },
        ],
        _ => unreachable!("bad node"),
    }
}

const NODE_NAMES: [(usize, &str); 7] = [
    (0, "sb_open"),
    (1, "bb_vs_limp"),
    (2, "sb_vs_limp_raise"),
    (3, "bb_vs_raise"),
    (4, "sb_vs_3bet"),
    (5, "bb_vs_4bet"),
    (6, "bb_vs_limp_3bet"),
];

struct Trainer {
    regrets: Vec<Vec<Vec<f64>>>,
    strategy_sum: Vec<Vec<Vec<f64>>>,
    equity: Vec<f64>,
}

impl Trainer {
    fn new(equity: Vec<f64>) -> Self {
        let mut regrets = Vec::with_capacity(7);
        let mut strategy_sum = Vec::with_capacity(7);
        for node in 0..7 {
            let count = actions_of(node).len();
            regrets.push(vec![vec![0.0; count]; HAND_CLASSES]);
            strategy_sum.push(vec![vec![0.0; count]; HAND_CLASSES]);
        }
        Self {
            regrets,
            strategy_sum,
            equity,
        }
    }

    fn strategy(&self, node: usize, class: usize) -> Vec<f64> {
        let regrets = &self.regrets[node][class];
        let sum: f64 = regrets.iter().copied().filter(|r| *r > 0.0).sum();
        if sum > 0.0 {
            regrets
                .iter()
                .map(|r| if *r > 0.0 { *r / sum } else { 0.0 })
                .collect()
        } else {
            vec![1.0 / regrets.len() as f64; regrets.len()]
        }
    }

    fn showdown_utility(&self, traverser: usize, hands: [usize; 2], contrib: [f64; 2]) -> f64 {
        let equity0 = self.equity[hands[0] * HAND_CLASSES + hands[1]];
        let pot = contrib[0] + contrib[1];
        let utility0 = equity0 * pot - contrib[0];
        if traverser == 0 {
            utility0
        } else {
            -utility0
        }
    }

    fn fold_utility(traverser: usize, actor: usize, contrib: [f64; 2]) -> f64 {
        if traverser == actor {
            -contrib[actor]
        } else {
            contrib[actor]
        }
    }

    fn traverse(
        &mut self,
        node: usize,
        traverser: usize,
        hands: [usize; 2],
        contrib: [f64; 2],
        reach: f64,
        weight: f64,
        rng: &mut Rng,
    ) -> f64 {
        let actor = actor_of(node);
        let actions = actions_of(node);
        if actor != traverser {
            let strategy = self.strategy(node, hands[actor]);
            let roll = rng.next_f64();
            let mut cumulative = 0.0;
            let mut chosen = actions.len() - 1;
            for (index, probability) in strategy.iter().enumerate() {
                cumulative += *probability;
                if roll <= cumulative {
                    chosen = index;
                    break;
                }
            }
            let action = actions[chosen];
            let mut next_contrib = contrib;
            next_contrib[actor] = action.total;
            return match action.next {
                Next::Fold => Self::fold_utility(traverser, actor, next_contrib),
                Next::Showdown => self.showdown_utility(traverser, hands, next_contrib),
                Next::Decision(next_node) => self.traverse(
                    next_node,
                    traverser,
                    hands,
                    next_contrib,
                    reach,
                    weight,
                    rng,
                ),
            };
        }

        let strategy = self.strategy(node, hands[traverser]);
        let mut values = Vec::with_capacity(actions.len());
        let mut node_value = 0.0;
        for (index, action) in actions.iter().enumerate() {
            let mut next_contrib = contrib;
            next_contrib[actor] = action.total;
            let value = match action.next {
                Next::Fold => Self::fold_utility(traverser, actor, next_contrib),
                Next::Showdown => self.showdown_utility(traverser, hands, next_contrib),
                Next::Decision(next_node) => self.traverse(
                    next_node,
                    traverser,
                    hands,
                    next_contrib,
                    reach * strategy[index],
                    weight,
                    rng,
                ),
            };
            values.push(value);
            node_value += strategy[index] * value;
        }
        for (index, value) in values.iter().enumerate() {
            let regret = self.regrets[node][hands[traverser]][index] + (*value - node_value);
            self.regrets[node][hands[traverser]][index] = regret.max(0.0);
            self.strategy_sum[node][hands[traverser]][index] += strategy[index] * reach * weight;
        }
        node_value
    }

    fn run(&mut self, iterations: u64, rng: &mut Rng) {
        let combos = all_combos();
        for iteration in 1..=iterations {
            let combo_a = combos[rng.below(combos.len())];
            let combo_b = combos[rng.below(combos.len())];
            let hands = [class_index(combo_a.class), class_index(combo_b.class)];
            let weight = iteration as f64;
            self.traverse(0, 0, hands, START_CONTRIB, 1.0, weight, rng);
            self.traverse(0, 1, hands, START_CONTRIB, 1.0, weight, rng);
        }
    }

    fn average_strategies(&self) -> HashMap<usize, Vec<Vec<f64>>> {
        let mut result = HashMap::new();
        for node in 0..7 {
            let mut rows = Vec::with_capacity(HAND_CLASSES);
            for class in 0..HAND_CLASSES {
                let sums = &self.strategy_sum[node][class];
                let total: f64 = sums.iter().sum();
                if total > 0.0 {
                    rows.push(sums.iter().map(|value| value / total).collect());
                } else {
                    rows.push(vec![1.0 / sums.len() as f64; sums.len()]);
                }
            }
            result.insert(node, rows);
        }
        result
    }
}

fn sample_equity(
    class_a: Vec<(u8, u8)>,
    class_b: Vec<(u8, u8)>,
    samples: usize,
    rng: &mut Rng,
) -> f64 {
    if class_a.is_empty() || class_b.is_empty() {
        return 0.5;
    }
    let mut equity_sum = 0.0;
    for _ in 0..samples {
        let mut selected = None;
        for _ in 0..8 {
            let a = class_a[rng.below(class_a.len())];
            let b = class_b[rng.below(class_b.len())];
            if a.0 != b.0 && a.0 != b.1 && a.1 != b.0 && a.1 != b.1 {
                selected = Some((a, b));
                break;
            }
        }
        let Some((a, b)) = selected else {
            continue;
        };
        let mut used = [false; 52];
        used[a.0 as usize] = true;
        used[a.1 as usize] = true;
        used[b.0 as usize] = true;
        used[b.1 as usize] = true;
        let mut available: Vec<u8> = FULL_DECK
            .iter()
            .copied()
            .filter(|card| !used[*card as usize])
            .collect();
        let mut board = [0u8; 5];
        for slot in &mut board {
            let pick = rng.below(available.len());
            *slot = available.swap_remove(pick);
        }
        let score_a = eval_holdem([a.0, a.1], &board);
        let score_b = eval_holdem([b.0, b.1], &board);
        if score_a > score_b {
            equity_sum += 1.0;
        } else if score_a == score_b {
            equity_sum += 0.5;
        }
    }
    equity_sum / samples as f64
}

fn class_for_label(label: &str) -> usize {
    // Simple labels used only for trainer diagnostics.
    let bytes = label.as_bytes();
    let rank_index = |c: char| -> u8 {
        match c {
            '2' => 0,
            '3' => 1,
            '4' => 2,
            '5' => 3,
            '6' => 4,
            '7' => 5,
            '8' => 6,
            '9' => 7,
            'T' => 8,
            'J' => 9,
            'Q' => 10,
            'K' => 11,
            'A' => 12,
            _ => 0,
        }
    };
    let high = rank_index(bytes[0] as char);
    let low = rank_index(bytes[1] as char);
    let (h, l) = if high >= low {
        (high, low)
    } else {
        (low, high)
    };
    let class = if h == l {
        HandClass {
            high: h,
            low: l,
            suited: false,
            pair: true,
        }
    } else {
        HandClass {
            high: h,
            low: l,
            suited: bytes.get(2) == Some(&b's'),
            pair: false,
        }
    };
    class_index(class)
}

fn main() {
    let mut iterations = 2_000_000u64;
    let mut equity_samples = 80usize;
    let mut seed = 0x5042_5331u64;
    let mut output = "bots/pbs-1/assets/preflop_blueprint.json".to_string();
    let args: Vec<String> = env::args().skip(1).collect();
    let mut index = 0;
    while index < args.len() {
        let key = args[index].as_str();
        let value = args.get(index + 1).map(String::as_str).unwrap_or("");
        match key {
            "--iterations" => iterations = value.parse().expect("iterations"),
            "--equity-samples" => equity_samples = value.parse().expect("equity samples"),
            "--seed" => seed = value.parse().expect("seed"),
            "--output" => output = value.to_string(),
            other => panic!("unknown argument {other}"),
        }
        index += 2;
    }

    let mut rng = Rng::new(seed);
    let all_classes: Vec<HandClass> = (0..HAND_CLASSES).map(class_from_index).collect();
    let all_class_combos: Vec<Vec<(u8, u8)>> = all_classes
        .iter()
        .map(|class| {
            let _ = combo_count(*class);
            class_combos(*class)
        })
        .collect();

    eprintln!(
        "precomputing {}-class preflop equity matrix ({} samples/pair)...",
        HAND_CLASSES, equity_samples
    );
    let mut equity = vec![0.5; HAND_CLASSES * HAND_CLASSES];
    for class_a in 0..HAND_CLASSES {
        for class_b in (class_a + 1)..HAND_CLASSES {
            let value = sample_equity(
                all_class_combos[class_a].clone(),
                all_class_combos[class_b].clone(),
                equity_samples,
                &mut rng,
            );
            equity[class_a * HAND_CLASSES + class_b] = value;
            equity[class_b * HAND_CLASSES + class_a] = 1.0 - value;
        }
        if class_a % 26 == 0 {
            eprintln!("  equity row {class_a}/{HAND_CLASSES}");
        }
    }

    eprintln!("running {iterations} CFR+ external-sampling MCCFR iterations...");
    let mut trainer = Trainer::new(equity);
    trainer.run(iterations, &mut rng);
    let strategies = trainer.average_strategies();

    let mut nodes = Map::new();
    for (node, name) in NODE_NAMES {
        let rows: Vec<Value> = strategies[&node]
            .iter()
            .map(|probabilities| {
                Value::Array(
                    probabilities
                        .iter()
                        .map(|value| json!((*value * 1_000_000.0).round() / 1_000_000.0))
                        .collect(),
                )
            })
            .collect();
        if node == 0 {
            for label in ["AA", "KK", "AKs", "QJo", "72o"] {
                let class = class_for_label(label);
                eprintln!(
                    "{label} class={class} {name} = {:?}",
                    strategies[&node][class]
                );
            }
        }
        nodes.insert(name.to_string(), Value::Array(rows));
    }
    let artifact = json!({
        "version": 1,
        "solver": "cfr+ external-sampling MCCFR",
        "tree_version": 1,
        "iterations": iterations,
        "equity_samples": equity_samples,
        "seed": seed,
        "nodes": Value::Object(nodes)
    });
    if let Some(parent) = Path::new(&output).parent() {
        fs::create_dir_all(parent).expect("create output directory");
    }
    fs::write(&output, serde_json::to_string_pretty(&artifact).unwrap()).expect("write artifact");
    eprintln!("wrote {output}");
}
