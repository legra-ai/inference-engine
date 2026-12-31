//! The order in which shapes get their focus nodes.
use super::{
    Check, Plan,
    plan::{ListTest, Planned},
    shape_use::ShapeUse,
};

impl Plan {
    /// The longest way to each use of a shape from one that nothing refers to. There are no
    /// cycles.
    pub(super) fn layers(shapes: &[Planned]) -> Vec<usize> {
        let below = |number: usize| {
            let shape = ShapeUse::from_number(number as u64);
            shapes[shape.place()].below(shape)
        };
        // bounded: by the statements of the shapes graph, as all here.
        let count = 2 * shapes.len();
        let mut references = vec![0_usize; count];
        for number in 0..count {
            below(number).for_each(|next| references[next.number() as usize] += 1);
        }
        let mut layers = vec![0; count];
        let mut open: Vec<_> = (0..count)
            .filter(|number| references[*number] == 0)
            .collect();
        while let Some(number) = open.pop() {
            for next in below(number).map(|next| next.number() as usize) {
                layers[next] = layers[next].max(layers[number] + 1);
                references[next] -= 1;
                if references[next] == 0 {
                    open.push(next);
                }
            }
        }
        layers
    }
}
impl Planned {
    /// The shapes that get focus nodes from this one.
    pub fn below(&self, own: ShapeUse) -> impl Iterator<Item = ShapeUse> {
        let properties = self.properties.iter();
        let members = self.checks.iter().filter_map(|check| match check {
            Check::Members(members) => Some(members.shapes.as_slice()),
            Check::List(ListTest::Members(shape)) | Check::Reifiers { shape, .. } => {
                Some(std::slice::from_ref(shape))
            }
            _ => None,
        });
        let properties = properties.map(move |place| own.beside(*place));
        properties.chain(members.flatten().flatten().copied())
    }
}
