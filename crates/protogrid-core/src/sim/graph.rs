// SPDX-License-Identifier: MPL-2.0
//! The flow graph of a blueprint: what each facility does and the wires between their ports.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::calc::{Rates, facility_rate};
use crate::catalog::{
	BuildingDef, Catalog, Depot, EnvironmentSpec, Flow, ItemId, ItemKind, Layer, Logistics, PortDef, Storage,
};
use crate::geometry::{Placement, PortPlacement, Tile};
use crate::model::{ConduitId, Facility, FacilityId, PortRef, Sheet, SheetId, StorageMode};
use crate::power::power_report;
use crate::{Blueprint, Scenario};

/// An item a facility takes or makes per minute, with the layer that carries it.
#[derive(Debug, Clone)]
pub(super) struct Lane {
	pub item: ItemId,
	pub layer: Layer,
	pub rate: f64,
}

#[derive(Debug, Clone)]
pub(super) enum Role {
	Source(Vec<Lane>),
	/// Takes everything it is given.
	Sink,
	/// Projects a gaseous environment while it receives enough of an accepted gas.
	Environment(EnvironmentSpec),
	/// What it makes per minute at full speed, one entry per hosted recipe.
	Machine {
		machines: Vec<MachineSpec>,
		passthrough: Option<crate::catalog::Passthrough>,
		activation: Option<crate::catalog::Activation>,
	},
	Bridge,
	/// Gives outputs in port order.
	Splitter,
	Converger,
	Control {
		item: Option<ItemId>,
		limit: Option<f64>,
	},
	/// An underground inlet or outlet; its lane is the wire that joins the two ends.
	Link,
	/// A depot part: it deposits into, withdraws from or does both with its sheet's pool. `enabled`
	/// is the sheet's depot flag.
	Depot {
		sheet: SheetId,
		deposit: bool,
		withdraw: Vec<DepotPort>,
		enabled: bool,
	},
	/// A Protocol Stash: holds its slots and flushes them to its sheet's pool in remote mode.
	Storage {
		sheet: SheetId,
		mode: StorageMode,
		enabled: bool,
	},
	Idle,
	Unpowered,
}

/// One output port a depot part withdraws through.
#[derive(Debug, Clone)]
pub(super) struct DepotPort {
	pub port: usize,
	pub item: ItemId,
	pub layer: Layer,
}

/// One recipe a facility runs, with the outputs it makes at full speed.
#[derive(Debug, Clone)]
pub(super) struct MachineSpec {
	pub outputs: Vec<Lane>,
	/// The gas whose active environment this recipe needs.
	pub environment: Option<ItemId>,
}

#[derive(Debug, Clone)]
pub(super) struct Port {
	pub def: PortDef,
	pub wire: Option<usize>,
}

#[derive(Debug, Clone)]
pub(super) struct Node {
	pub id: FacilityId,
	pub role: Role,
	pub ports: Vec<Port>,
	/// The wired ports of each flow, in port order, cached when the graph is built.
	inputs: Vec<(usize, usize)>,
	outputs: Vec<(usize, usize)>,
	/// The output wires of each layer, in port order, so the tick loop does not filter per item.
	belt_outputs: Vec<usize>,
	pipe_outputs: Vec<usize>,
}

impl Node {
	/// The wires into this node and the ports they end on, in port order.
	pub(super) fn ins(&self) -> &[(usize, usize)] {
		&self.inputs
	}

	pub(super) fn outs(&self) -> &[(usize, usize)] {
		&self.outputs
	}

	/// The output wires of one layer, in port order.
	pub(super) fn outs_on(&self, layer: Layer) -> &[usize] {
		match layer {
			Layer::Belt => &self.belt_outputs,
			Layer::Pipe => &self.pipe_outputs,
		}
	}

	/// Fills the cached wire lists from the ports, after every wire has been attached.
	fn cache_wires(&mut self) {
		self.inputs = self.wired(Flow::Input);
		self.outputs = self.wired(Flow::Output);
		self.belt_outputs = self.output_wires(Layer::Belt);
		self.pipe_outputs = self.output_wires(Layer::Pipe);
	}

	fn wired(&self, flow: Flow) -> Vec<(usize, usize)> {
		let wired = self.ports.iter().enumerate();
		wired
			.filter(|(_, port)| port.def.flow == flow)
			.filter_map(|(index, port)| Some((index, port.wire?)))
			.collect()
	}

	fn output_wires(&self, layer: Layer) -> Vec<usize> {
		self.outputs
			.iter()
			.filter(|(port, _)| self.ports[*port].def.layer == layer)
			.map(|&(_, wire)| wire)
			.collect()
	}

	/// The wire on the output straight across from input `port`, as a bridge passes it on.
	pub(super) fn across(&self, port: usize) -> Option<usize> {
		let input = self.ports[port].def;
		self.ports
			.iter()
			.find(|other| {
				other.def.flow == Flow::Output
					&& other.def.layer == input.layer
					&& other.def.side == input.side.opposite()
			})?
			.wire
	}
}

/// A belt or pipe run between two ports, or two ports that touch. An end without a port delivers
/// nothing and takes nothing.
#[derive(Debug, Clone)]
pub(super) struct Wire {
	pub from: Option<PortRef>,
	pub to: Option<PortRef>,
	pub layer: Layer,
	/// The conduits that make up the wire; empty when the ports touch.
	pub conduits: Vec<ConduitId>,
}

#[derive(Debug, Default)]
pub(super) struct Graph {
	pub nodes: Vec<Node>,
	pub wires: Vec<Wire>,
	index: BTreeMap<FacilityId, usize>,
}

impl Graph {
	pub(super) fn node_of(&self, port: Option<PortRef>) -> Option<&Node> {
		self.nodes.get(*self.index.get(&port?.facility)?)
	}
}

pub(super) fn build(blueprint: &Blueprint, catalog: &Catalog, scenario: &Scenario) -> Graph {
	let mut graph = Graph::default();
	for (&sheet_id, sheet) in blueprint.sheets() {
		let unpowered = power_report(sheet, catalog).unpowered;
		for (&id, facility) in &sheet.facilities {
			let Some(def) = catalog.building(&facility.building) else {
				continue;
			};
			let role = role_of(
				catalog,
				def,
				facility,
				sheet_id,
				sheet.depot,
				scenario.sources.get(&id).copied(),
				unpowered.contains(&id),
			);
			let ports = def.ports.iter().map(|&def| Port { def, wire: None }).collect();
			graph.index.insert(id, graph.nodes.len());
			graph.nodes.push(Node {
				id,
				role,
				ports,
				inputs: Vec::new(),
				outputs: Vec::new(),
				belt_outputs: Vec::new(),
				pipe_outputs: Vec::new(),
			});
		}
		let (wires, links) = sheet_wires(sheet, catalog);
		let base = graph.wires.len();
		for (offset, wire) in wires.iter().enumerate() {
			for (end, flow) in [(wire.from, Flow::Output), (wire.to, Flow::Input)] {
				attach(&mut graph, end, flow, base + offset);
			}
		}
		for (facility, _) in links {
			if let Some(&node) = graph.index.get(&facility) {
				graph.nodes[node].role = Role::Link;
			}
		}
		graph.wires.extend(wires);
	}
	for node in &mut graph.nodes {
		node.cache_wires();
	}
	graph
}

fn attach(graph: &mut Graph, end: Option<PortRef>, flow: Flow, wire: usize) {
	let Some(end) = end else { return };
	let port = graph
		.index
		.get(&end.facility)
		.and_then(|&node| graph.nodes[node].ports.get_mut(end.port))
		.filter(|port| port.def.flow == flow);
	if let Some(port) = port {
		port.wire = Some(wire);
	}
}

fn layer_of(catalog: &Catalog, item: &ItemId) -> Layer {
	match catalog.item(item).map(|def| def.kind) {
		Some(ItemKind::Liquid | ItemKind::Gas) => Layer::Pipe,
		_ => Layer::Belt,
	}
}

fn lanes(catalog: &Catalog, rates: &Rates) -> Vec<Lane> {
	rates
		.iter()
		.map(|(item, &rate)| Lane {
			item: item.clone(),
			layer: layer_of(catalog, item),
			rate,
		})
		.collect()
}

/// What a source delivers: the item it is set to at the rate its data gives, else the scenario's. `None`
/// for a building that is no source, or one with no item or no rate yet.
fn source_rates(
	catalog: &Catalog,
	def: &BuildingDef,
	facility: &Facility,
	scenario_rate: Option<f64>,
) -> Option<Rates> {
	let item = facility.settings.item.clone()?;
	let from_data = def.extraction.as_ref().and_then(|found| found.per_minute);
	let rate = from_data.or(scenario_rate).filter(|rate| *rate > 0.0)?;
	def.can_source(catalog).then(|| Rates::from([(item, rate)]))
}

/// What a depot building does: a bus idles, a loader deposits, an unloader withdraws, and a PAC
/// does both.
fn depot_role(def: &BuildingDef, facility: &Facility, sheet: SheetId, enabled: bool) -> Option<Role> {
	let (deposit, withdraw) = match def.depot? {
		Depot::Port | Depot::Section => return Some(Role::Idle),
		Depot::Loader => (true, Vec::new()),
		Depot::Unloader => (false, withdraw_ports(def, facility)),
		Depot::Store => (true, withdraw_ports(def, facility)),
	};
	Some(Role::Depot {
		sheet,
		deposit,
		withdraw,
		enabled,
	})
}

/// The output belt ports a depot part withdraws through. Per-port items win; an old save with none
/// uses its one item on every output port.
fn withdraw_ports(def: &BuildingDef, facility: &Facility) -> Vec<DepotPort> {
	let belt_outputs = || {
		def.ports
			.iter()
			.enumerate()
			.filter(|(_, port)| port.flow == Flow::Output && port.layer == Layer::Belt)
	};
	let chosen: Vec<(usize, ItemId)> = if facility.settings.port_items.is_empty() {
		match &facility.settings.item {
			Some(item) => belt_outputs().map(|(port, _)| (port, item.clone())).collect(),
			None => Vec::new(),
		}
	} else {
		facility
			.settings
			.port_items
			.iter()
			.filter_map(|(&port, item)| {
				let def = def.ports.get(port)?;
				(def.flow == Flow::Output && def.layer == Layer::Belt).then(|| (port, item.clone()))
			})
			.collect()
	};
	chosen
		.into_iter()
		.map(|(port, item)| DepotPort {
			port,
			item,
			layer: Layer::Belt,
		})
		.collect()
}

fn role_of(
	catalog: &Catalog,
	def: &BuildingDef,
	facility: &Facility,
	sheet: SheetId,
	sheet_depot: bool,
	scenario_rate: Option<f64>,
	unpowered: bool,
) -> Role {
	if unpowered {
		return Role::Unpowered;
	}
	if let Some(role) = depot_role(def, facility, sheet, sheet_depot) {
		return role;
	}
	if def.storage == Some(Storage::Protocol) {
		return Role::Storage {
			sheet,
			mode: facility.settings.storage_mode,
			enabled: sheet_depot,
		};
	}
	if let Some(rates) = source_rates(catalog, def, facility, scenario_rate) {
		return Role::Source(lanes(catalog, &rates));
	}
	match def.logistics {
		Some(Logistics::Bridge) => return Role::Bridge,
		Some(Logistics::Splitter) => return Role::Splitter,
		Some(Logistics::Converger) => return Role::Converger,
		Some(Logistics::UndergroundInlet | Logistics::UndergroundOutlet) => return Role::Link,
		None => {}
	}
	if def.control_layer().is_some() {
		return Role::Control {
			item: facility.settings.item.clone(),
			limit: facility.settings.limit.map(f64::from),
		};
	}
	if let Some(spec) = def.environment.clone() {
		return Role::Environment(spec);
	}
	let recipes: Vec<&crate::catalog::RecipeDef> =
		facility.recipes().filter_map(|id| catalog.recipe(id)).collect();
	// A forge of luminance is a machine even with no recipe: its arrays run on the activation
	// input alone.
	if !recipes.is_empty() || def.formation_slots.is_some() {
		let machines = recipes
			.into_iter()
			.map(|recipe| {
				let rate = facility_rate(FacilityId(0), recipe);
				MachineSpec {
					outputs: lanes(catalog, &rate.outputs),
					environment: recipe.required_environment.clone(),
				}
			})
			.collect();
		return Role::Machine {
			machines,
			passthrough: def.passthrough,
			activation: def.activation.clone(),
		};
	}
	let runs_recipes = catalog
		.recipes
		.values()
		.any(|recipe| catalog.runs(&def.id, recipe));
	let takes = def.ports.iter().any(|port| port.flow == Flow::Input);
	if takes && !runs_recipes {
		Role::Sink
	} else {
		Role::Idle
	}
}

/// The wires of one sheet, and the wire each underground facility passes its lane through.
fn sheet_wires(sheet: &Sheet, catalog: &Catalog) -> (Vec<Wire>, Vec<(FacilityId, usize)>) {
	let mut wires: Vec<Option<Wire>> = sheet
		.conduits
		.iter()
		.map(|(&id, conduit)| {
			Some(Wire {
				from: conduit.from,
				to: conduit.to,
				layer: conduit.layer,
				conduits: vec![id],
			})
		})
		.collect();
	// A direct touch is a wire too, so an underground outlet touching a port still passes its lane on.
	let conduit_wires: Vec<Wire> = wires.iter().flatten().cloned().collect();
	wires.extend(
		touching_wires(sheet, catalog, &conduit_wires)
			.into_iter()
			.map(Some),
	);
	let mut links = Vec::new();
	for link in &sheet.undergrounds {
		let ending = |wires: &[Option<Wire>], port: PortRef, end: fn(&Wire) -> Option<PortRef>| {
			wires
				.iter()
				.position(|wire| wire.as_ref().is_some_and(|wire| end(wire) == Some(port)))
		};
		let inbound = ending(&wires, link.inlet, |wire| wire.to);
		let outbound = ending(&wires, link.outlet, |wire| wire.from);
		let joined = match (inbound, outbound) {
			(Some(inbound), Some(outbound)) => {
				let outbound = wires[outbound].take().map(|wire| (wire.to, wire.conduits));
				let wire = wires[inbound].as_mut().filter(|_| outbound.is_some());
				if let (Some(wire), Some((to, conduits))) = (wire, outbound) {
					wire.to = to;
					wire.conduits.extend(conduits);
				}
				Some(inbound)
			}
			(Some(inbound), None) => {
				wires[inbound].iter_mut().for_each(|wire| wire.to = None);
				Some(inbound)
			}
			(None, Some(outbound)) => {
				wires[outbound].iter_mut().for_each(|wire| wire.from = None);
				Some(outbound)
			}
			(None, None) => None,
		};
		links.extend(
			joined.into_iter().flat_map(|wire| {
				[link.inlet.facility, link.outlet.facility].map(|facility| (facility, wire))
			}),
		);
	}
	let mut kept: Vec<Wire> = Vec::new();
	let mut renumber: HashMap<usize, usize> = HashMap::new();
	for (old, wire) in wires.into_iter().enumerate() {
		if let Some(wire) = wire {
			renumber.insert(old, kept.len());
			kept.push(wire);
		}
	}
	let links = links
		.into_iter()
		.filter_map(|(facility, wire)| Some((facility, *renumber.get(&wire)?)))
		.collect();
	(kept, links)
}

/// Wires between an unused output and an unused input that face each other across no conduit.
fn touching_wires(sheet: &Sheet, catalog: &Catalog, wires: &[Wire]) -> Vec<Wire> {
	let used: BTreeSet<PortRef> = wires
		.iter()
		.flat_map(|wire| wire.from.into_iter().chain(wire.to))
		.collect();
	let mut inputs: HashMap<Tile, Vec<(PortRef, PortPlacement)>> = HashMap::new();
	let mut outputs = Vec::new();
	for (&facility, placed) in &sheet.facilities {
		let Some(def) = catalog.building(&placed.building) else {
			continue;
		};
		let placement = Placement {
			def,
			at: placed.at,
			rotation: placed.rotation,
		};
		for (port, at) in placement.ports().enumerate() {
			let port = PortRef { facility, port };
			match at.flow {
				_ if used.contains(&port) => {}
				Flow::Input => inputs.entry(at.tile).or_default().push((port, at)),
				Flow::Output => outputs.push((port, at)),
			}
		}
	}
	outputs
		.into_iter()
		.filter_map(|(from, out)| {
			let facing = inputs.get(&out.outside())?;
			let (to, _) = facing.iter().find(|(_, input)| out.faces(input))?;
			Some(Wire {
				from: Some(from),
				to: Some(*to),
				layer: out.layer,
				conduits: Vec::new(),
			})
		})
		.collect()
}
