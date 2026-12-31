//! The Snowflake method as reference (`docs/snowflake-design.md` § The
//! Snowflake method, § Descriptions and the prompt). Phrased as what the
//! method suggests, never as rules: the writer decides how closely to
//! follow it (SD10, SD11).

/// Goal, the method's suggestions, and useful questions for a step.
pub fn reference(
    step: &str,
) -> (
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
) {
    match step {
        "sentence" => (
            "The whole story in one sentence.",
            &[
                "The method suggests fewer than 15 words.",
                "It suggests describing characters instead of naming them (\"a harbor navigator\", not \"Mara\").",
                "It suggests tying the big picture to the personal: the character with the most to lose, and what they want to win.",
            ],
            &[
                "Who loses most if this goes wrong?",
                "What do they want to win?",
            ],
        ),
        "paragraph" => (
            "The sentence grown into a paragraph: a setup, the disasters, and an ending.",
            &[
                "The method suggests about five sentences: one for the setup, one per disaster, one for the ending.",
                "It places the disasters at about a quarter, a half, and three quarters of the way through.",
                "It suggests the first disaster may come from outside, and the later ones from the hero's own attempts to fix things.",
            ],
            &[
                "What does the hero do that makes things worse?",
                "How does the ending answer what the sentence promised?",
            ],
        ),
        "characters" => (
            "A one-page sheet for each major character.",
            &[
                "The method suggests, for each character: a one-sentence storyline, a motivation (abstract), a goal (concrete), a conflict (what stops them), an epiphany (what they learn), and a one-paragraph storyline.",
                "It suggests revising the sentence and paragraph if a character shows you something new.",
            ],
            &[
                "What stops them?",
                "What do they believe at the start that isn't true?",
            ],
        ),
        "page" => (
            "Each sentence of the paragraph grown into a paragraph.",
            &[
                "The method suggests every paragraph but the last ends in a disaster, and the last tells the ending.",
                "It notes this page works as a proposal synopsis.",
            ],
            &["What happens between one disaster and the next?"],
        ),
        "character-synopses" => (
            "Each major character's story, told from their point of view.",
            &[
                "The method suggests about a page for each major character and half a page for others.",
            ],
            &["What does this character think happened at the turning point?"],
        ),
        "four-pages" => (
            "Each paragraph of the one-page synopsis grown to about a page.",
            &[
                "The method expects you to go back and fix earlier steps while doing this.",
            ],
            &["Why does each character act as they do here?"],
        ),
        "charts" => (
            "A full chart for each character.",
            &[
                "The method suggests details such as history, description, motivation, and goal.",
                "Its key question is how the character changes by the end.",
            ],
            &["How is this character different on the last page?"],
        ),
        "scenes" => (
            "A list of scenes: whose point of view, and what happens.",
            &[
                "The method suggests one row per scene with the POV character and what happens, and optionally expected length.",
                "It suggests every scene carry a conflict; a scene without one gets one or is cut.",
            ],
            &[
                "Which scene is each disaster?",
                "What does each side want in this scene?",
            ],
        ),
        "narratives" => (
            "A few paragraphs per scene, with its essential conflict.",
            &["The method's author calls this step optional and no longer does it himself."],
            &["What is the essential conflict of this scene?"],
        ),
        "draft" => (
            "Build the outline from the scene list, then write.",
            &["The method treats the design documents as living: fix them as the draft teaches you."],
            &[],
        ),
        _ => (
            "A step the writer added to their plan.",
            &[],
            &["What do you want this step to give you?"],
        ),
    }
}
