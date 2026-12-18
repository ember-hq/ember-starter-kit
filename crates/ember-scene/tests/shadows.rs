//! v0.4 L3: shadows (ADR-101). What the tree gives the renderer with
//! each light: the outlines of what stops it.

use std::sync::Arc;

use ember_core::math::Rect;
use ember_core::{Color, Variant};
use ember_scene::{
    CollisionShape2D, Darkness2D, DrawContext, Light2D, Node, Node2D, NodeName, NodeTree,
    Occluder2D, Shape2D, Tile, TileMap, TileSet,
};
use ember_servers::{MockRenderer, Outlines, RecordedCall, RenderFeature, RenderingServer};
use glam::Vec2;

const VIEW: Rect = Rect {
    x: 0.0,
    y: 0.0,
    w: 320.0,
    h: 240.0,
};

/// The lights and their shadows, as the darkness drew them.
fn lit(tree: &NodeTree, shadows: bool) -> (Vec<ember_servers::Light>, Vec<Outlines>) {
    let mut r = MockRenderer::new();
    if shadows {
        r.grant(RenderFeature::Shadows);
    }
    r.begin_frame(VIEW);
    tree.draw(&mut DrawContext::new(&mut r));
    r.end_frame();
    r.take_calls()
        .into_iter()
        .find_map(|c| match c {
            RecordedCall::DrawLights {
                lights, shadows, ..
            } => Some((lights, shadows)),
            _ => None,
        })
        .expect("the darkness is drawn")
}

fn add(tree: &mut NodeTree, node: impl Node) {
    let root = tree.root().unwrap();
    let id = tree.insert(node);
    tree.attach(id, root).unwrap();
}

/// A wall map: `#` collides, `~` (grass) does not; cells of 10.
fn walls(rows: &[&str]) -> TileMap {
    let set = TileSet::new()
        .with_tile(Tile::solid('#', "wall", Color::WHITE))
        .with_tile(Tile {
            collides: false,
            ..Tile::solid('~', "grass", Color::WHITE)
        });
    let mut map = TileMap::from_rows(rows, Vec2::splat(10.0)).with_tile_set(Arc::new(set));
    map.collision_layer = 1;
    map
}

fn lamp(at: Vec2, radius: f32) -> Light2D {
    let mut l = Light2D::new(radius, Color::WHITE).at(at);
    l.shadows = true;
    l
}

fn room() -> NodeTree {
    let mut tree = NodeTree::with_root(Node2D::new());
    add(&mut tree, Darkness2D::new(Color::BLACK));
    tree
}

#[test]
fn a_light_with_shadows_is_given_the_walls_and_shapes_in_its_reach() {
    let mut tree = room();
    // Two walls and a tuft of grass near the lamp, a wall far away.
    add(&mut tree, walls(&["#~#                         #"]));
    let mut pillar = Shape2D::rect(Vec2::splat(4.0), Color::WHITE).at(Vec2::new(50.0, 30.0));
    pillar.casts_shadow = true;
    add(&mut tree, pillar);
    add(
        &mut tree,
        Shape2D::rect(Vec2::splat(4.0), Color::WHITE).at(Vec2::new(30.0, 30.0)),
    );
    let mut crate_ = CollisionShape2D::circle(5.0).at(Vec2::new(20.0, 50.0));
    crate_.casts_shadow = true;
    add(&mut tree, crate_);
    add(&mut tree, lamp(Vec2::new(20.0, 30.0), 40.0));
    add(
        &mut tree,
        Light2D::new(40.0, Color::WHITE).at(Vec2::new(20.0, 30.0)),
    );

    let (lights, shadows) = lit(&tree, true);
    assert_eq!(lights.len(), 2);
    assert!(lights[0].shadows && !lights[1].shadows);
    assert_eq!(shadows.len(), 2, "one list per light");
    let mine: Vec<&[Vec2]> = shadows[0].iter().collect();
    let (faces, shapes): (Vec<&[Vec2]>, Vec<&[Vec2]>) =
        mine.into_iter().partition(|o| o.len() == 2);
    assert_eq!(faces.len(), 8, "two walls of four faces each: {faces:?}");
    assert!(faces.iter().any(|f| f.contains(&Vec2::new(10.0, 10.0))));
    assert!(faces.iter().any(|f| f.contains(&Vec2::new(30.0, 0.0))));
    assert!(
        !faces.iter().any(|f| f.contains(&Vec2::new(280.0, 0.0))),
        "out of reach"
    );
    assert_eq!(shapes.len(), 2, "the pillar, the crate");
    assert!(shapes[0].contains(&Vec2::new(52.0, 32.0)), "the pillar");
    assert!(shapes[1].len() > 12, "the crate is round");
    assert!(shadows[1].is_empty(), "a light without shadows has none");
}

#[test]
fn shadows_can_all_be_turned_off_and_need_a_renderer_that_draws_them() {
    let mut tree = room();
    add(&mut tree, walls(&["##"]));
    add(&mut tree, lamp(Vec2::new(10.0, 30.0), 40.0));
    assert_eq!(lit(&tree, true).1[0].len(), 4, "one wall, four faces");
    assert!(lit(&tree, false).1.is_empty(), "a backend without them");
    assert!(tree.shadows());
    tree.set_shadows(false);
    assert!(!tree.shadows());
    let (lights, shadows) = lit(&tree, true);
    assert_eq!(lights.len(), 1, "the light still shines");
    assert!(shadows.is_empty());
}

#[test]
fn a_map_casts_only_with_a_collision_layer_and_its_switch_on() {
    let mut no_layer = walls(&["#"]);
    no_layer.collision_layer = 0;
    assert!(!no_layer.casts_shadow(), "a floor or a backdrop");
    let mut off = walls(&["#"]);
    assert!(off.casts_shadow());
    assert!(off.set_property("casts_shadow", &Variant::Bool(false)));
    assert_eq!(off.get_property("casts_shadow"), Some(Variant::Bool(false)));
    assert!(!off.casts_shadow());
    assert!(!TileMap::default().casts_shadow(), "no tile set, no tiles");
}

#[test]
fn a_moved_or_turned_map_casts_where_its_tiles_are() {
    let mut map = walls(&["#"]);
    map.transform.position = Vec2::new(100.0, 0.0);
    map.transform.scale = Vec2::splat(2.0);
    let space = map.transform.to_affine();
    let mut out = Outlines::new();
    map.occluders(space, &light_at(Vec2::new(110.0, -20.0)), &mut out);
    assert_eq!(out.len(), 4, "the wall is in reach");
    let corners: Vec<Vec2> = out.iter().flatten().copied().collect();
    for corner in [Vec2::new(100.0, 0.0), Vec2::new(120.0, 20.0)] {
        assert!(corners.contains(&corner), "{corners:?}");
    }
    out.clear();
    map.occluders(space, &light_at(Vec2::new(-100.0, 0.0)), &mut out);
    assert!(out.is_empty(), "out of reach");
}

fn light_at(center: Vec2) -> ember_servers::Light {
    let mut l = ember_servers::Light {
        center,
        radius: 30.0,
        color: Color::WHITE,
        energy: 1.0,
        direction: 0.0,
        spread: std::f32::consts::TAU,
        softness: 0.0,
        shadows: true,
        blur: 0.0,
    };
    l.center = center;
    l
}

#[test]
fn a_wall_casts_from_its_faces_merged_and_turned_to_the_open_side() {
    let map = walls(&["###", "#  "]);
    let mut out = Outlines::new();
    map.occluders(
        glam::Affine2::IDENTITY,
        &light_at(Vec2::new(20.0, 15.0)),
        &mut out,
    );
    let faces: Vec<(Vec2, Vec2)> = out.iter().map(|f| (f[0], f[1])).collect();
    assert_eq!(faces.len(), 6, "an L of six faces: {faces:?}");
    // The top, all along, solid below it (on its right going +x).
    assert!(faces.contains(&(Vec2::new(0.0, 0.0), Vec2::new(30.0, 0.0))));
    // Under the arm, solid above: it runs back.
    assert!(faces.contains(&(Vec2::new(30.0, 10.0), Vec2::new(10.0, 10.0))));
    let pieces = out.shadows(Vec2::new(20.0, 15.0), 30.0);
    assert!(
        !pieces.is_empty(),
        "the lamp below the arm is stopped by it"
    );
}

#[test]
fn a_lamp_set_in_a_wall_shines_out_of_it() {
    let map = walls(&["###"]);
    let mut out = Outlines::new();
    map.occluders(
        glam::Affine2::IDENTITY,
        &light_at(Vec2::new(15.0, 5.0)),
        &mut out,
    );
    let faces: Vec<_> = out.iter().collect();
    assert!(
        !faces
            .iter()
            .any(|f| f.iter().all(|p| (10.0..=20.0).contains(&p.x) && p.y == 0.0)),
        "its own cell gives no face: {faces:?}"
    );
    let pieces = out.shadows(Vec2::new(15.0, 5.0), 30.0);
    assert!(!shaded(&pieces, Vec2::new(15.0, -10.0)), "out of the top");
    assert!(!shaded(&pieces, Vec2::new(15.0, 20.0)), "out of the bottom");
    assert!(
        shaded(&pieces, Vec2::new(5.0, -1.0)),
        "not through its neighbour"
    );
}

/// True if `p` is inside one of `pieces` (convex, one way round).
fn shaded(pieces: &Outlines, p: Vec2) -> bool {
    pieces
        .iter()
        .any(|o| (0..o.len()).all(|i| (o[(i + 1) % o.len()] - o[i]).perp_dot(p - o[i]) >= 0.0))
}

#[test]
fn the_new_properties_are_off_by_default_and_set_by_name() {
    let mut light = Light2D::default();
    assert!(!light.shadows);
    assert!(light.set_property("shadows", &Variant::Bool(true)));
    assert!(light.shadows);
    let mut shape = Shape2D::default();
    assert!(!shape.casts_shadow());
    assert!(shape.set_property("casts_shadow", &Variant::Bool(true)));
    assert!(shape.casts_shadow());
    let mut body = CollisionShape2D::default();
    assert!(!body.casts_shadow());
    assert!(body.set_property("casts_shadow", &Variant::Bool(true)));
    assert!(body.casts_shadow());
}

#[test]
fn a_tile_that_lets_light_through_casts_nothing_but_still_collides() {
    // `-` is glass: it collides, but light goes through it (ADR-105).
    let set = TileSet::from_ron(
        r#"(tile_size: (10.0, 10.0), tiles: [
            (symbol: '#', name: "wall"),
            (symbol: '-', name: "glass", casts_shadow: false),
            (symbol: '~', name: "grass", collides: false, casts_shadow: true),
        ])"#,
    )
    .unwrap();
    assert!(set.tile('#').unwrap().casts(), "the default casts");
    let glass = set.tile('-').unwrap();
    assert!(glass.collides && !glass.casts_shadow && !glass.casts());
    assert!(
        !set.tile('~').unwrap().casts(),
        "what does not collide never casts"
    );
    let text = set.to_ron();
    assert_eq!(
        text.matches("casts_shadow").count(),
        1,
        "only the glass: {text}"
    );
    assert_eq!(TileSet::from_ron(&text).unwrap(), set);

    let mut map = TileMap::from_rows(&["-~#"], Vec2::splat(10.0)).with_tile_set(Arc::new(set));
    map.collision_layer = 1;
    let mut out = Outlines::new();
    map.occluders(
        glam::Affine2::IDENTITY,
        &light_at(Vec2::new(15.0, 20.0)),
        &mut out,
    );
    assert_eq!(out.len(), 4, "the wall's four faces only: {:?}", out);
    assert!(out.iter().flatten().all(|p| p.x >= 20.0), "{out:?}");
    // A glass tile in a wall makes the wall's faces stop at it.
    let set = Arc::new(
        TileSet::new()
            .with_tile(Tile::solid('#', "wall", Color::WHITE))
            .with_tile(Tile {
                casts_shadow: false,
                ..Tile::solid('-', "glass", Color::WHITE)
            }),
    );
    let mut wall = TileMap::from_rows(&["#-#"], Vec2::splat(10.0)).with_tile_set(set);
    wall.collision_layer = 1;
    let mut out = Outlines::new();
    wall.occluders(
        glam::Affine2::IDENTITY,
        &light_at(Vec2::new(15.0, 20.0)),
        &mut out,
    );
    let pieces = out.shadows(Vec2::new(15.0, 20.0), 30.0);
    assert!(!shaded(&pieces, Vec2::new(15.0, -5.0)), "through the glass");
    assert!(
        shaded(&pieces, Vec2::new(2.0, -1.0)),
        "not through the wall"
    );
}

#[test]
fn an_occluder_casts_its_polygon_where_its_transform_puts_it() {
    // A wedge, turned a quarter and doubled, right of the lamp.
    let mut wedge = Occluder2D::new(vec![
        Vec2::new(0.0, 0.0),
        Vec2::new(10.0, 0.0),
        Vec2::new(0.0, 5.0),
    ])
    .at(Vec2::new(40.0, 30.0));
    wedge.transform.rotation = std::f32::consts::FRAC_PI_2;
    wedge.transform.scale = Vec2::splat(2.0);
    let mut tree = room();
    add(&mut tree, wedge);
    add(&mut tree, lamp(Vec2::new(10.0, 30.0), 60.0));
    let (_, shadows) = lit(&tree, true);
    let outlines: Vec<Vec<Vec2>> = shadows[0].iter().map(<[Vec2]>::to_vec).collect();
    assert_eq!(outlines.len(), 1, "{outlines:?}");
    let near = |a: Vec2, b: Vec2| a.distance(b) < 1e-3;
    // (10, 0) turned a quarter and doubled is (0, 20); (0, 5) is (-10, 0).
    for corner in [
        Vec2::new(40.0, 30.0),
        Vec2::new(40.0, 50.0),
        Vec2::new(30.0, 30.0),
    ] {
        assert!(
            outlines[0].iter().any(|p| near(*p, corner)),
            "{corner} in {outlines:?}"
        );
    }
    let pieces = shadows[0].shadows(Vec2::new(10.0, 30.0), 60.0);
    assert!(shaded(&pieces, Vec2::new(60.0, 36.0)), "behind it");
    assert!(!shaded(&pieces, Vec2::new(20.0, 36.0)), "before it");
}

#[test]
fn an_occluder_hidden_or_with_too_few_points_casts_nothing() {
    let square = Occluder2D::default();
    assert_eq!(square.points.len(), 4, "a new one is a square");
    assert!(square.casts_shadow());
    assert_eq!(
        square.local_bounds(),
        Some(Rect::new(-16.0, -16.0, 32.0, 32.0))
    );
    let mut line = Occluder2D::new(vec![Vec2::ZERO, Vec2::X * 10.0]);
    assert!(!line.casts_shadow(), "two points are not an outline");
    assert!(line.set_property(
        "points",
        &Variant::Array(vec![
            Variant::Vec2(Vec2::ZERO),
            Variant::Vec2(Vec2::new(10.0, 0.0)),
            Variant::Vec2(Vec2::new(5.0, 5.0)),
        ])
    ));
    assert!(line.casts_shadow());
    // In a line: no area, nothing cast.
    let mut flat = Occluder2D::new(vec![Vec2::ZERO, Vec2::X, Vec2::X * 2.0]);
    let mut out = Outlines::new();
    flat.occluders(glam::Affine2::IDENTITY, &light_at(Vec2::ZERO), &mut out);
    assert!(out.is_empty());
    // Hidden, it lets the light through.
    flat.points = Occluder2D::default().points;
    let mut tree = room();
    let mut hidden = flat.at(Vec2::new(40.0, 30.0));
    assert!(hidden.set_property("visible", &Variant::Bool(false)));
    add(&mut tree, hidden);
    add(&mut tree, lamp(Vec2::new(10.0, 30.0), 60.0));
    assert!(lit(&tree, true).1[0].is_empty());
    // Out of reach, too.
    let mut tree = room();
    add(&mut tree, Occluder2D::default().at(Vec2::new(300.0, 30.0)));
    add(&mut tree, lamp(Vec2::new(10.0, 30.0), 60.0));
    assert!(lit(&tree, true).1[0].is_empty());
}

#[test]
fn a_light_s_shadow_blur_reaches_the_renderer_scaled_with_it() {
    let mut light = Light2D::default();
    assert_eq!(light.shadow_blur, 0.0, "sharp by default");
    assert!(light.set_property("shadow_blur", &Variant::Float(3.0)));
    assert_eq!(light.get_property("shadow_blur"), Some(Variant::Float(3.0)));
    light.shadows = true;
    light.transform.position = Vec2::new(10.0, 30.0);
    light.transform.scale = Vec2::splat(2.0);
    let mut tree = room();
    add(&mut tree, light);
    let mut box_ = Shape2D::rect(Vec2::splat(4.0), Color::WHITE).at(Vec2::new(40.0, 30.0));
    box_.casts_shadow = true;
    add(&mut tree, box_);
    let (lights, shadows) = lit(&tree, true);
    assert_eq!(lights[0].blur, 6.0, "twice as big, as its radius");
    assert_eq!(lights[0].radius, 128.0);
    let wedges = shadows[0].penumbrae(lights[0].center, lights[0].radius, lights[0].blur);
    assert_eq!(wedges.len(), 2, "a soft edge each side of the box's shadow");
    // A negative blur is no blur.
    let mut sharp = Light2D::default();
    sharp.shadow_blur = -1.0;
    assert_eq!(sharp.light(glam::Affine2::IDENTITY).unwrap().blur, 0.0);
}
