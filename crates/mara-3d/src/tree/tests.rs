use super::*;

const SIZE: (u32, u32) = (100, 50);

fn instance(space: &Space, slot: usize) -> &[f32] {
    &space.instances[slot * INSTANCE..][..INSTANCE]
}

/// Where the middle of each instance is.
fn places(space: &Space) -> Vec<[f32; 3]> {
    (0..space.instances.len() / INSTANCE)
        .map(|slot| [3, 7, 11].map(|i| instance(space, slot)[i]))
        .collect()
}

#[test]
fn nothing_changed_is_the_same_picture() {
    let mut tree = Tree::new();
    let id = tree.insert(None, Some(Mesh::cube(1.0)), true);
    let first = tree.picture(SIZE);
    assert!(!tree.set_at(id, Vec3::ZERO), "it is there already");
    assert!(!tree.set_camera(Camera::default()));
    assert!(Arc::ptr_eq(&first, &tree.picture(SIZE)));
    let larger = tree.picture((200, 50));
    assert_eq!(larger.size, (200, 50));
    assert!(larger.revision > first.revision);
}

#[test]
fn moving_a_group_moves_only_what_is_in_it() {
    let mut tree = Tree::new();
    let mesh = Mesh::cube(1.0);
    let group = tree.insert(None, None, true);
    let inside = tree.insert(Some(group), Some(mesh.clone()), true);
    let outside = tree.insert(None, Some(mesh), true);
    tree.set_at(inside, Vec3::new(1.0, 0.0, 0.0));
    tree.set_at(outside, Vec3::new(9.0, 9.0, 9.0));
    let before = tree.picture(SIZE);
    assert_eq!(before.draws.len(), 1, "equal shapes share a draw");
    assert_eq!(before.draws[0].count, 2);

    tree.set_turn(group, Turn::y(90.0));
    let after = tree.picture(SIZE);
    let changed: Vec<usize> = (0..2)
        .filter(|&slot| instance(&before, slot) != instance(&after, slot))
        .collect();
    assert_eq!(changed.len(), 1);
    let [x, y, z] = places(&after)[changed[0]];
    assert!(x.abs() < 1e-6 && y == 0.0 && (z + 1.0).abs() < 1e-6);
    assert!(Arc::ptr_eq(&before.draws[0].mesh, &after.draws[0].mesh));
}

#[test]
fn hidden_and_removed_nodes_take_theirs_along() {
    let mut tree = Tree::new();
    let group = tree.insert(None, None, true);
    for _ in 0..3 {
        tree.insert(Some(group), Some(Mesh::cube(1.0)), true);
    }
    let other = tree.insert(None, Some(Mesh::cube(1.0)), true);
    assert_eq!(tree.picture(SIZE).draws.len(), 4);
    tree.set_shown(group, false);
    assert_eq!(tree.picture(SIZE).draws.len(), 1);
    tree.set_shown(group, true);
    assert_eq!(tree.picture(SIZE).draws.len(), 4);
    tree.remove(group);
    assert_eq!(tree.picture(SIZE).draws.len(), 1);
    tree.remove(other);
    let empty = tree.picture(SIZE);
    assert!(empty.draws.is_empty() && empty.instances.is_empty());
    assert_eq!(tree.items().count(), 0);
}

#[test]
fn see_through_nodes_come_last_and_farthest_first() {
    let mut tree = Tree::new();
    let glass = Material::new(Color::WHITE.with_alpha(0.5));
    let mesh = Mesh::cube(1.0);
    tree.set_camera(Camera::new((0.0, 0.0, 10.0), Vec3::ZERO));
    for z in [3.0, -3.0, 0.0] {
        let id = tree.insert(None, Some(mesh.clone()), true);
        tree.set_at(id, Vec3::new(0.0, 0.0, z));
        tree.set_material(id, glass.clone());
    }
    tree.insert(None, Some(mesh), true);
    let order = |space: &Space| {
        assert!(!space.draws[0].see_through);
        let places = places(space);
        let glass = space.draws[1..].iter();
        glass
            .map(|d| places[d.first as usize / INSTANCE][2])
            .collect::<Vec<_>>()
    };
    assert_eq!(order(&tree.picture(SIZE)), [-3.0, 0.0, 3.0]);
    tree.set_camera(Camera::new((0.0, 0.0, -10.0), Vec3::ZERO).flat(4.0));
    assert_eq!(order(&tree.picture(SIZE)), [3.0, 0.0, -3.0]);
}

#[test]
fn places_that_are_no_numbers_do_no_harm() {
    let mut tree = Tree::new();
    for i in 0..60 {
        let id = tree.insert(None, Some(Mesh::cube(1.0)), true);
        tree.set_material(id, Color::WHITE.with_alpha(0.5).into());
        let z = if i % 3 == 0 { f32::NAN } else { i as f32 };
        tree.set_at(id, Vec3::new(0.0, 0.0, z));
    }
    assert_eq!(tree.picture(SIZE).draws.len(), 60);
}

#[test]
fn a_softer_shadow_is_wider_and_never_read_with_gaps() {
    let width = |soft: f32, picture| {
        let (side, spread) = map_size(soft, picture);
        // Each place blends two pixels, so more than that apart would show steps.
        assert!(spread <= 2.2, "{soft}");
        spread / side as f32
    };
    for picture in [(300, 200), (1920, 1080)] {
        let widths: Vec<f32> = (0..=20).map(|i| width(i as f32 / 20.0, picture)).collect();
        assert!(widths.is_sorted(), "{widths:?}");
    }
}

#[test]
fn a_mirrored_node_shows_its_backs() {
    let mut tree = Tree::new();
    let id = tree.insert(None, Some(Mesh::cube(1.0)), true);
    assert!(!tree.picture(SIZE).draws[0].two_sided);
    tree.set_size(id, Vec3::new(-1.0, 1.0, 1.0));
    assert!(tree.picture(SIZE).draws[0].two_sided);
}

#[test]
fn the_sun_sees_everything_that_throws_a_shadow() {
    let mut tree = Tree::new();
    let light = tree.add_light();
    tree.set_light(light, Light::sun((1.0, -1.0, 0.3)).shadow());
    let floor = tree.insert(None, Some(Mesh::plane(100.0, 100.0)), false);
    for x in [-4.0, 5.0] {
        let id = tree.insert(None, Some(Mesh::ball(1.0)), true);
        tree.set_at(id, Vec3::new(x, 1.0, 0.0));
    }
    let space = tree.picture(SIZE);
    let map = space.depth.as_ref().expect("a shadow");
    assert_eq!(map.draws.len(), 2, "the floor is left out");
    let m = Mat4(std::array::from_fn(|c| {
        std::array::from_fn(|r| map.globals[c * 4 + r])
    }));
    for p in [[-5.0, 1.0, 0.0], [6.0, 2.0, 0.0], [5.0, 0.0, -1.0]] {
        let [x, y, z, w] = m.apply([p[0], p[1], p[2], 1.0]);
        assert!(w == 1.0 && x.abs() <= 1.0 && y.abs() <= 1.0 && (0.0..=1.0).contains(&z));
    }
    tree.set_light(light, Light::sun((1.0, -1.0, 0.3)));
    assert!(tree.picture(SIZE).depth.is_none());
    assert!(tree.item(floor).is_some());
}
