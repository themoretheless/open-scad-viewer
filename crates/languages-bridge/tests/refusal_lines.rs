//! A refusal names the statement its author wrote, not the step the compiler made of it.
use value_codec::Value;

fn refused(source: &str) -> (String, Option<u64>) {
    let text = languages_bridge::execute_rush_frontend(source);
    let result: Value = value_codec::from_str(&text).unwrap();
    assert_eq!(result["ok"].as_bool(), Some(false), "{text}");
    let error = &result["error"];
    (
        error["message"].as_str().unwrap().to_owned(),
        error["line"].as_u64(),
    )
}

#[test]
fn a_step_that_cannot_be_made_names_its_statement() {
    for (source, words, line) in [
        (
            "// @rush/1\nwide = 2mm\nshow box(wide, 1mm, 0mm)\n",
            "Box dimensions must be positive.",
            3,
        ),
        (
            "// @rush/1\na = box(1mm,1mm,1mm)\nb = a.scale([1,1,0])\n\nshow b\n",
            "Scale factors must be nonzero.",
            3,
        ),
        // The statement of the body, not the one that shows it.
        (
            "// @rush/1\nfn part w: length ret box(w,w,0mm)\nwall = part(2mm)\nshow wall\n",
            "Box dimensions must be positive.",
            3,
        ),
    ] {
        assert_eq!(refused(source), (words.to_owned(), Some(line)), "{source}");
    }
}

#[test]
fn a_field_of_an_exact_shape_names_its_statement_and_itself() {
    for (source, words, line) in [
        (
            "// @rush/1\npin = brep_cylinder(18deg, 8mm)\nshow pin.brep_tessellate(8)\n",
            "Rush line 2, radius: Expected length^1 angle^0, received length^0 angle^1.",
            2,
        ),
        (
            "// @rush/1\nblock = brep_box([0,0,0],[1mm,8mm,3mm])\nshow block.brep_tessellate(\"many\")\n",
            "Rush line 3, segments: This sequence/expression is not supported in a NURBS field",
            3,
        ),
        (
            "// @rush/1\nblock = brep_box([0,0,0],[1mm,8mm,3mm])\nassert block.isWatertight()\nshow block.brep_tessellate(8)\n",
            "Rush line 3: NURBS text checks are not supported; use the build topology report",
            3,
        ),
    ] {
        assert_eq!(refused(source), (words.to_owned(), Some(line)), "{source}");
    }
}

#[test]
fn a_check_that_fails_names_its_own_statement() {
    let program = "// @rush/1\nparam gap = 1mm\nassert(gap > 0mm)\nassert(gap > 2mm).message(\"Gap is too small\")\nshow box(1mm,1mm,1mm)\n";
    let (words, line) = refused(program);
    assert!(words.starts_with("Gap is too small"), "{words}");
    assert_eq!(line, Some(4));
}

#[test]
fn a_compiled_program_tells_where_its_steps_and_checks_came_from() {
    let source = "// @rush/1\nparam size = 4mm\nblock = box(size,size,size)\nassert block.isWatertight()\nshow block.move(x:1mm)\n";
    let result: Value =
        value_codec::from_str(&languages_bridge::execute_rush_frontend(source)).unwrap();
    let compiled = &result["value"];
    let nodes = compiled["document"]["nodes"].as_array().unwrap();
    let line = |op: &str| {
        let node = nodes
            .iter()
            .find(|node| node["op"].as_str() == Some(op))
            .unwrap();
        compiled["node_lines"][node["id"].as_str().unwrap()].as_u64()
    };
    assert_eq!((line("box"), line("translate")), (Some(3), Some(5)));
    let check = compiled["geometry_assertions"][0]["id"].as_str().unwrap();
    assert_eq!(compiled["check_lines"][check].as_u64(), Some(4));
}
