//! `TransformStack`: the node transforms in effect while drawing
//! (ADR-064).

use crate::Camera2d;
use glam::Affine2;

/// Nested node transforms. `current()` is the product of every pushed
/// transform, outermost first; an empty stack is the identity.
#[derive(Debug, Clone, Default)]
pub struct TransformStack {
    stack: Vec<Affine2>,
}

impl TransformStack {
    pub fn new() -> Self {
        Self::default()
    }

    /// Compose `t` with the current transform: `t` maps the new local
    /// space into the current one.
    pub fn push(&mut self, t: Affine2) {
        let next = self.current() * t;
        self.stack.push(next);
    }

    /// Restore the transform before the matching push. Popping an empty
    /// stack is ignored.
    pub fn pop(&mut self) {
        self.stack.pop();
    }

    pub fn current(&self) -> Affine2 {
        self.stack.last().copied().unwrap_or(Affine2::IDENTITY)
    }

    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    pub fn clear(&mut self) {
        self.stack.clear();
    }

    /// The camera that draws through the current transform, when the
    /// transform folds into one ([`Camera2d::folded`]).
    pub fn folded_camera(&self, camera: Camera2d) -> Option<Camera2d> {
        camera.folded(self.current())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec2;

    #[test]
    fn test_push_composes_and_pop_restores() {
        let mut s = TransformStack::new();
        assert_eq!(s.current(), Affine2::IDENTITY);
        s.push(Affine2::from_translation(Vec2::new(10.0, 0.0)));
        s.push(Affine2::from_scale(Vec2::splat(2.0)));
        assert_eq!(
            s.current().transform_point2(Vec2::ONE),
            Vec2::new(12.0, 2.0)
        );
        s.pop();
        assert_eq!(
            s.current().transform_point2(Vec2::ONE),
            Vec2::new(11.0, 1.0)
        );
        s.pop();
        s.pop();
        assert_eq!(s.depth(), 0);
    }
}
