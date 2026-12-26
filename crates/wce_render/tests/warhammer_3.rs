//! What Warhammer III's models and materials say to the renderer, read from files made for these tests.

use wce_formats::xml_doc::XmlDoc;
use wce_render::warhammer_3::{MaterialFile, ModelFile};

fn doc(text: &str) -> XmlDoc {
    XmlDoc::parse(text.as_bytes().to_vec()).unwrap()
}

#[test]
fn a_model_gives_the_materials_of_its_first_level_of_detail() {
    let model = ModelFile::read(&doc("<model version=\"1\">\n  <geometry>A\\Dome.rigid_model_v2</geometry>\n  <materials>\n\
         <material lod_index=\"0\" part_index=\"1\">b.xml.material</material>\n\
         <material lod_index=\"1\" part_index=\"1\">far.xml.material</material>\n\
         <material lod_index=\"0\" part_index=\"0\"> a.xml.material </material>\n</materials>\n</model>"))
    .unwrap();
    assert_eq!(model.geometry, "a/dome.rigid_model_v2");
    assert_eq!(model.materials.into_iter().collect::<Vec<_>>(), [(0, "a.xml.material".to_owned()), (1, "b.xml.material".to_owned())]);
    assert_eq!(ModelFile::read(&doc("<model><materials/></model>")), None);
}

#[test]
fn a_model_without_a_version_lists_its_materials_in_the_meshes_order() {
    let model = ModelFile::read(&doc("<model><geometry>dome.rigid_model_v2</geometry><materials><material>a.xml.material</material>\
         <material>b.xml.material</material></materials></model>"))
    .unwrap();
    assert_eq!(model.materials.into_iter().collect::<Vec<_>>(), [(0, "a.xml.material".to_owned()), (1, "b.xml.material".to_owned())]);
}

#[test]
fn a_material_gives_its_shader_its_textures_by_slot_and_its_parameters_in_order() {
    let material =
        MaterialFile::read(&doc("<material>\n <name>sky</name>\n <shader>shaders/sky.xml.shader</shader>\n <textures>\n  <texture>\n   \
         <slot version=\"2\">t_colour</slot>\n   <source>Tex\\Sky.dds</source>\n  </texture>\n  <texture><slot>t_none</slot></texture>\n \
         </textures>\n <params>\n  <param><name>power</name><type>float</type><value>0.5</value></param>\n  \
         <param><name>tint</name><type>float3</type><value>1, 2,3</value></param>\n </params>\n</material>"))
        .unwrap();
    assert_eq!(material.shader, "shaders/sky.xml.shader");
    assert_eq!(material.textures.into_iter().collect::<Vec<_>>(), [("t_colour".to_owned(), "tex/sky.dds".to_owned())]);
    assert_eq!(material.parameters, [0.5, 1.0, 2.0, 3.0]);
    assert_eq!(MaterialFile::read(&doc("<material><name>sky</name></material>")), None);
}
