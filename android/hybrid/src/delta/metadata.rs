use super::{push_row_str, push_str, Session};
#[cfg(exact_dynamic_colours)]
use crate::dynamic_colours;
#[cfg(exact_native)]
use exact_scene::FieldHints;
#[cfg(exact_canvas_images)]
use exact_scene::ImageSource;
use exact_scene::Label;

impl Session {
    #[inline]
    fn placeholder_role_argb(&self, _dark: bool) -> Option<u32> {
        #[cfg(exact_dynamic_colours)]
        if let Some(p) = self.dynamic_colours.palette {
            return Some(p.role(dynamic_colours::MaterialRole::OnSurfaceVariant, _dark));
        }
        None
    }

    pub(super) fn encode_metadata(&mut self, buf: &mut Vec<u8>, id: u32, dark: bool) {
        push_row_str(buf, self.snapshot.row::<Label>(id));
        let name = self.engine.test_identifier(id);
        push_str(buf, name.unwrap_or_default());
        if let Some(name) = name {
            self.test_ids.insert(id, name.to_owned());
        } else {
            self.test_ids.remove(&id);
        }
        #[cfg(exact_canvas_images)]
        let image_url = match self.snapshot.row::<ImageSource>(id) {
            Some((src, s)) if src.kind == 2 => crate::symbols::encode_symbol(s)
                .unwrap_or_else(|| format!("symbol:{s}"))
                .into(),
            // Only resolved symbols use the vector prefix. Escape a leading
            // colon too so distinct invalid sources stay distinct.
            Some((_, s)) if s.starts_with(crate::symbols::VECTOR_PREFIX) || s.starts_with(':') => {
                format!(":{s}").into()
            }
            Some((_, s)) => std::borrow::Cow::Borrowed(s.as_str()),
            None => "".into(),
        };
        #[cfg(not(exact_canvas_images))]
        let image_url = "";
        push_str(buf, &image_url);
        #[cfg(exact_native)]
        push_row_str(buf, self.snapshot.row::<FieldHints>(id));
        #[cfg(not(exact_native))]
        push_str(buf, "");
        // A shadow prefixes the field tag. Its low bit selects the effective scheme.
        #[cfg(all(exact_native, feature = "box-shadows"))]
        if let Some((_, wire)) = self.snapshot.row::<exact_scene::BoxShadow>(id) {
            buf.push(0x80 | u8::from(dark));
            push_str(buf, wire);
        }
        crate::fields::encode_field_hints(
            buf,
            &self.snapshot,
            id,
            dark,
            false,
            self.placeholder_role_argb(dark),
        );
    }
}
