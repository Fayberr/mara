// The numbers all shaders of a scene share. What follows closes the struct, after the places
// of bones where there are any.

struct Point {
    // xyz and how far it shines.
    at: vec4<f32>,
    light: vec4<f32>,
}

struct Shared {
    view: mat4x4<f32>,
    // What the sun sees, from 0 to 1 in x and y with y down, and depth.
    sun_view: mat4x4<f32>,
    // Where the viewer is, or with w = 0 the direction toward them.
    eye: vec4<f32>,
    sky: vec4<f32>,
    ground: vec4<f32>,
    // Toward the sun, and 1 if it throws shadows.
    sun: vec4<f32>,
    // Its light, and how many point lights follow.
    sun_light: vec4<f32>,
    // Of the shadow map: a pixel in x and y, a pixel in the scene, how far apart it is read.
    map: vec4<f32>,
    points: array<Point, 8>,
