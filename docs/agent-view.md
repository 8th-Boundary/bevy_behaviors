# Faction jobs scene

From the workspace root:

```powershell
cargo run --release -p bevy_behaviors --example agent_view
```

The two factions start with 2,000 agents total on separate sides and do not know one another. Scouts and other agents report local sightings; a faction can target the last reported position after discovery. The default population limit is 500,000. Pyramid tops indicate faction and bases indicate job. Beacons mark spawn regions.

Each faction has a coordinator that checks supplies and intelligence every 60 updates. It assigns woodcutting, farming, mining, transport, refining, building, forestry, guard, recon, and raider jobs. Recon reports influence the enemy depot selected for raids. Recruitment adjusts to the desired military share, available housing, and supplies. Agents can change between worker and soldier classes after completing a job, when suitable housing is available.

Personal behavior takes priority over the faction job. Workers periodically look for nearby enemy soldiers and flee; badly injured soldiers retreat from threats. Their assigned job and any reserved cargo or construction materials are preserved while they flee, and they resume afterwards. Awareness is local and staggered, not omniscient; workers do not fight back.

Resource nodes supply wood, food, stone, and metal ore. Wood appears as trees, food as crops, and stone and ore as different rocks. Miners collect either stone or ore; ore can be stored, transported, and plundered but has no refining or construction use yet. Refiners turn one wood into two lumber, one food into ten rations, or one stone into two bricks. Transporters move batches of 20 units between allied depots. Foresters replant exhausted wood or food nodes: planting takes 180 updates and regrowth takes 1,800 updates. Agents need one ration every 20 seconds; a missed meal costs five health.

Builders work for 180 simulation ticks on a home, barracks, refinery, or fort. Costs are 10 wood + 5 lumber, 10 lumber + 5 bricks, 10 wood + 10 bricks, and 20 wood + 10 stone respectively. A home houses 128 workers and a barracks houses 64 soldiers. Completed buildings appear as individual small blocks around their depot. Builders anticipate housing demand and maintain refineries and defenses, reserving materials while work is underway. Buildings have individual navigation obstacles but share their depot's health. Forts reduce nearby damage, capped at 30. Raiders damage depot health and carry supplies home; builders repair it using one wood and one brick.

Every 60 updates factions recruit new agents, using one ration and one wood per worker or one ration and one lumber per soldier, subject to housing, supplies, and the population cap. Each faction has half of the ID capacity. Dead agents wait five seconds, then respawn at the same cost if housing and supplies are available; the existing entity is reused. Failed attempts retry after one second. Reserved construction materials and undelivered cargo return to their source if the agent dies. Growth to the cap depends on the economy and survival; it is not guaranteed.

At the default movement speed, long-distance jobs can take several minutes. `--speed 40` accelerates movement for experimentation; timers and other simulation rules still use their normal update cadence.

There are no initial dividing walls. Lakes are impassable and agents route around them; boats and bridges are not implemented. Buildings and depots use the same positions for rendering and obstacle checks; agents take local detours around them. This is local steering, not a navmesh or a complete pathfinder, so complex blockages can still trap agents. Bounded crowd sampling reduces overlap but does not guarantee collision-free motion in dense crowds. Guards patrol allied depots and respond to raid alerts. Dead agents are hidden after three seconds; their entities remain available for respawn. The simulation has no win condition yet.

The interactive setup menu configures population cap, starting population, resource-node count, movement speed, and faction colors. During the run, use the simulation-speed slider or **0x**, **1x**, and **10x** buttons. At 0x simulation ticks stop, while the camera and UI remain usable. At 10x the simulation requests ten times as many ticks; Bevy caps catch-up time under load, so the achieved rate may be lower. The current model still has exactly two factions, two settlements per faction, and a 960-by-960 map. Press **1** for faction 1's depot, **2** for a resource, **3** for faction 2's depot, and **4** for an overview. Fly with **WASD**, **Space/Ctrl** for camera-local up/down, **Shift**, and right mouse look. Use `--agents N` for the population cap, `--initial-agents N` for the starting population, `--resource-nodes 16|32|64`, `--workers N`, `--speed N`, `--sim-speed 0..10`, and `--view N`. For a full-population stress test, set both population flags to 500000. Runs with `--frames` and headless runs start automatically without the menu.

For an AI-only run:

```powershell
cargo run --release -p bevy_behaviors --example agent_view -- --headless --workers 8 --warmup 60 --frames 2400
```

Simulation ticks use a fixed 1/60-second step; rendering and camera controls use real time. Headless mode advances real time by a fixed 1/60 second per rendered frame. For a repeatable visual workload, use `--fixed-step --workers 8 --warmup 60 --frames 600 --view 4`. Gathering, construction, planting, regrowth, diplomacy, and coordinator cadence are measured in simulation ticks. Agents use dispersed service points and varied obstacle detours to reduce crowding.

The overlay always shows population, FPS, longest frame, and update information. The Factions panel displays two independent Jobs/Settlements views side by side. Other buttons show economy, military, timing, or color-key panels; **Hide** closes the details. Timing includes per-stage minimum/average/maximum wall times and entity counts. Some stages run concurrently and overlap. Render CPU excludes extraction; GPU time is not measured. Headless runs check agent counts, health/respawns, plan errors, and conservation of resources taken from nodes.
