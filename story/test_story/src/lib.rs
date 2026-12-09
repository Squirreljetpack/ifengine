#![allow(dead_code)]

pub mod chap1;

#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct State {
    pub job: Option<String>,
    pub weather: String,
    pub miles: usize,
    pub days: usize,
    pub rations: usize,
    pub popup: bool,
    pub i: usize,
}

ifengine::context!(State);

pub type Game = ifengine::Game<State>;
pub fn new() -> Game {
    ifengine::Game!(chap1::rainy_day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_story_runs() {
        let mut game = new();
        let view = game.view().expect("failed to render rainy_day");
        assert!(view.pageid.0.ends_with("rainy_day"));
    }

    #[test]
    fn test_embedded_weather_station_choice_and_link() {
        use ifengine::view::Object;

        let mut game = new();
        let view = game.view().expect("failed to render rainy_day");

        // Find the embedded Object::Embed
        let embedded_obj = view
            .inner
            .iter()
            .find(|obj| matches!(obj.object, Object::Embed(..)));
        assert!(embedded_obj.is_some(), "weather_station should be embedded");

        let Object::Embed(sub_view, _) = &embedded_obj.unwrap().object else {
            unreachable!()
        };
        assert!(sub_view.pageid.0.ends_with("weather_station"));
        assert_ne!(sub_view.pageid, view.pageid);

        // Verify choice and link inside embedded sub_view
        let has_choice = sub_view
            .inner
            .iter()
            .any(|obj| matches!(obj.object, Object::Choice(..)));
        assert!(has_choice, "embedded sub_view must contain Object::Choice");

        // Find the link to sensor_logs in the embedded sub_view
        let mut link_action = None;
        for obj in &sub_view.inner {
            if let Object::Paragraph(line, _) = &obj.object {
                for span in &line.spans {
                    if span.active() {
                        link_action = Some(span.action.clone());
                    }
                }
            }
        }
        assert!(
            link_action.is_some(),
            "embedded sub_view must contain link action"
        );

        // Trigger the link action: navigate to sensor_logs
        game.inner
            .handle_action(link_action.unwrap())
            .expect("action should succeed");
        let logs_view = game.view().expect("should render sensor_logs");
        assert!(logs_view.pageid.0.ends_with("sensor_logs"));

        // Find the back button in sensor_logs
        let mut back_action = None;
        for obj in &logs_view.inner {
            if let Object::Paragraph(line, _) = &obj.object {
                for span in &line.spans {
                    if span.active() {
                        back_action = Some(span.action.clone());
                    }
                }
            }
        }
        assert!(back_action.is_some(), "sensor_logs must have a back action");

        // Trigger back action: return to rainy_day
        game.inner
            .handle_action(back_action.unwrap())
            .expect("back should succeed");
        let return_view = game.view().expect("should render rainy_day after back");
        assert!(return_view.pageid.0.ends_with("rainy_day"));

        // Now test choice collapsing:
        // Frontends can dispatch choices directly using choice_key:
        let Object::Embed(sub_view_after_back, _) = &return_view
            .inner
            .iter()
            .find(|obj| matches!(obj.object, Object::Embed(..)))
            .unwrap()
            .object
        else {
            unreachable!()
        };
        let choice_key = sub_view_after_back
            .inner
            .iter()
            .find_map(|stamped| {
                if let Object::Choice(_) = &stamped.object {
                    stamped.id
                } else {
                    None
                }
            })
            .expect("must have choice key");

        // Dispatch choice 0 ("Check barometer") directly with choice_key:
        game.inner.handle_choice(choice_key, 0);

        // Re-render rainy_day:
        let updated_view = game
            .view()
            .expect("should render rainy_day with collapsed choice");
        let Object::Embed(updated_sub_view, _) = &updated_view
            .inner
            .iter()
            .find(|obj| matches!(obj.object, Object::Embed(..)))
            .unwrap()
            .object
        else {
            unreachable!()
        };

        // Verify the choice COLLAPSED!
        let has_uncollapsed_choice = updated_sub_view
            .inner
            .iter()
            .any(|obj| matches!(obj.object, Object::Choice(..)));
        assert!(
            !has_uncollapsed_choice,
            "choice in embedded view should now be collapsed into Paragraph!"
        );

        let has_replacement = updated_sub_view.inner.iter().any(|obj| {
            if let Object::Paragraph(line, _) = &obj.object {
                line.text().contains("barometric pressure is 982 hPa")
            } else {
                false
            }
        });
        assert!(
            has_replacement,
            "collapsed replacement text must be present in embedded view!"
        );
    }

    #[test]
    fn test_cover_story_replace_and_timed_choice() {
        use ifengine::view::Object;

        let mut game = new();
        let view = game.view().expect("failed to render rainy_day");

        // 1. Initial state: verify linkreplace is displayed as a link
        let mut replace_link_action = None;
        for obj in &view.inner {
            if let Object::Paragraph(line, _) = &obj.object {
                if line.text().contains("wanted criminal") {
                    for span in &line.spans {
                        if span.content.contains("wanted criminal") {
                            replace_link_action = span.action.clone().take();
                        }
                    }
                }
            }
        }
        assert!(
            replace_link_action.is_some(),
            "wanted criminal link must be present initially"
        );

        // Verify that the cover story choices are NOT visible yet
        let has_treasure_hunter = view.inner.iter().any(|obj| match &obj.object {
            Object::Choice(choices) => choices
                .iter()
                .any(|(_, l)| l.text().contains("treasure hunter")),
            Object::Paragraph(l, _) => l.text().contains("treasure hunter"),
            _ => false,
        });
        assert!(
            !has_treasure_hunter,
            "choices should not be visible before link is clicked"
        );
        assert_eq!(game.context.job, None);

        // 2. Click the linkreplace action
        game.inner
            .handle_action(replace_link_action.unwrap())
            .expect("action should succeed");
        let view2 = game.view().expect("should render after clicking replace");

        // Verify link was replaced with cover story paragraph
        let has_obviously = view2.inner.iter().any(|obj| {
            if let Object::Paragraph(line, _) = &obj.object {
                line.text().contains("cover story")
            } else {
                false
            }
        });
        assert!(has_obviously, "replacement paragraph must be visible");

        // Verify choices are now present and have the "in-500" transition class
        let cover_choice = view2
            .inner
            .iter()
            .find_map(|stamped| {
                if let Object::Choice(choices) = &stamped.object {
                    if choices
                        .iter()
                        .any(|(_, l)| l.text().contains("treasure hunter"))
                    {
                        Some((stamped.id.unwrap(), choices.clone()))
                    } else {
                        None
                    }
                } else {
                    None
                }
            })
            .expect("cover story choice must be present after replace");

        let (choice_key, choice_lines) = cover_choice;
        assert_eq!(choice_lines.len(), 3);

        let expected_classes = ["in-2000", "in-2500", "in-3000"];
        for (i, (_, line)) in choice_lines.iter().enumerate() {
            let cls = expected_classes[i];
            let has_cls = line.classes.iter().any(|c| c == cls)
                || line
                    .spans
                    .iter()
                    .any(|s| s.classes.iter().any(|c| c == cls));
            assert!(has_cls, "choice option {i} must have class '{cls}'");
        }

        // 3. Select choice 0 ("treasure hunter")
        game.inner.handle_choice(choice_key, 0);
        let view3 = game.view().expect("should render after choosing job");

        // Verify state was updated
        assert_eq!(game.context.job.as_deref(), Some("treasure hunter"));

        // Verify job is displayed after the choice
        let has_job_display = view3.inner.iter().any(|obj| {
            if let Object::Paragraph(line, _) = &obj.object {
                line.text().contains("Job: treasure hunter")
            } else {
                false
            }
        });
        assert!(
            has_job_display,
            "view must display 'Job: treasure hunter' after selection"
        );
    }

    #[test]
    fn test_choice_c_popup_modal_flow() {
        use ifengine::view::Object;

        let mut game = new();
        let view = game.view().expect("failed to render rainy_day");

        // Initially show_modal is false and popup is not rendered
        assert!(!game.context.popup);
        assert!(!game.context.popup);
        let has_popup = view.inner.iter().any(|obj| match &obj.object {
            Object::Embed(_, rd) => *rd == "popup" || *rd == "modal",
            Object::Paragraph(_, rd) => *rd == "popup" || *rd == "modal",
            _ => false,
        });
        assert!(!has_popup, "popup should not be rendered initially");

        // Find dynamic_choice (A, B, C)
        let dchoice_obj = view
            .inner
            .iter()
            .find(|obj| {
                if let Object::Choice(choices) = &obj.object {
                    choices.iter().any(|(_, l)| l.text() == "C")
                } else {
                    false
                }
            })
            .expect("must find choice with option C");

        let choice_key = dchoice_obj.id.expect("choice must have key");
        let Object::Choice(choices) = &dchoice_obj.object else {
            unreachable!()
        };
        let c_index = choices
            .iter()
            .position(|(_, l)| l.text() == "C")
            .expect("index of C");

        // Select Choice C
        game.inner.handle_choice(choice_key, c_index as u8);

        // Render view again: choice is processed and popup is now present!
        let popup_view = game.view().expect("should render rainy_day with popup");

        // State is updated by choice C
        assert!(game.context.popup, "choice C should set show_modal to true");
        assert!(game.context.popup, "choice C should set show_popup to true");

        let popup_embed = popup_view.inner.iter().find(|obj| match &obj.object {
            Object::Embed(_, rd) => *rd == "popup" || *rd == "modal",
            _ => false,
        });
        assert!(
            popup_embed.is_some(),
            "popup embed should be present in view"
        );

        let Object::Embed(sub_view, rd) = &popup_embed.unwrap().object else {
            unreachable!()
        };
        assert_eq!(*rd, "popup");

        // Find the click! element in the popup
        let mut dismiss_action = None;
        for obj in &sub_view.inner {
            if let Object::Paragraph(line, _) = &obj.object {
                for span in &line.spans {
                    if span.content.contains("Dismiss") {
                        dismiss_action = span.action.clone().take();
                    }
                }
            }
        }
        assert!(
            dismiss_action.is_some(),
            "popup must contain Dismiss click! action"
        );

        // Trigger the Dismiss click!
        game.inner
            .handle_action(dismiss_action.unwrap())
            .expect("dismiss action should succeed");

        // Re-render: click is processed and popup is now closed!
        let view_after_dismiss = game
            .view()
            .expect("should render rainy_day after popup dismissal");
        assert!(
            !game.context.popup,
            "dismiss should set show_modal to false"
        );
        assert!(
            !game.context.popup,
            "dismiss should set show_popup to false"
        );

        let has_popup_after = view_after_dismiss
            .inner
            .iter()
            .any(|obj| match &obj.object {
                Object::Embed(_, rd) => *rd == "popup" || *rd == "modal",
                _ => false,
            });
        assert!(!has_popup_after, "popup should be gone after dismissal");

        // Re-open popup by selecting choice C again
        let reopen_choice_obj = view_after_dismiss
            .inner
            .iter()
            .find(|obj| {
                if let Object::Choice(choices) = &obj.object {
                    choices.iter().any(|(_, l)| l.text() == "C")
                } else {
                    false
                }
            })
            .expect("must find choice with option C after dismiss");

        let reopen_choice_key = reopen_choice_obj.id.expect("choice must have key");
        let Object::Choice(reopen_choices) = &reopen_choice_obj.object else {
            unreachable!()
        };
        let reopen_c_index = reopen_choices
            .iter()
            .position(|(_, l)| l.text() == "C")
            .expect("index of C");

        game.inner
            .handle_choice(reopen_choice_key, reopen_c_index as u8);

        // Render view again: popup is back!
        let reopened_view = game
            .view()
            .expect("should render rainy_day with reopened popup");
        assert!(
            game.context.popup,
            "second choice C should set show_modal to true"
        );
        assert!(
            game.context.popup,
            "second choice C should set show_popup to true"
        );

        let reopened_embed = reopened_view.inner.iter().find(|obj| match &obj.object {
            Object::Embed(_, rd) => *rd == "popup" || *rd == "modal",
            _ => false,
        });
        assert!(
            reopened_embed.is_some(),
            "reopened popup embed should be present in view"
        );

        let Object::Embed(reopened_sub_view, _) = &reopened_embed.unwrap().object else {
            unreachable!()
        };
        let mut second_dismiss_action = None;
        for obj in &reopened_sub_view.inner {
            if let Object::Paragraph(line, _) = &obj.object {
                for span in &line.spans {
                    if span.content.contains("Dismiss") {
                        second_dismiss_action = span.action.clone().take();
                    }
                }
            }
        }
        assert!(
            second_dismiss_action.is_some(),
            "reopened popup must contain Dismiss click! action"
        );

        // Trigger the Dismiss click a second time
        game.inner
            .handle_action(second_dismiss_action.unwrap())
            .expect("second dismiss action should succeed");

        // Re-render: click is processed and popup is closed again!
        let view_after_second_dismiss = game
            .view()
            .expect("should render rainy_day after second dismissal");
        assert!(
            !game.context.popup,
            "second dismiss should set show_modal to false"
        );
        assert!(
            !game.context.popup,
            "second dismiss should set show_popup to false"
        );

        let has_popup_after_second =
            view_after_second_dismiss
                .inner
                .iter()
                .any(|obj| match &obj.object {
                    Object::Embed(_, rd) => *rd == "popup" || *rd == "modal",
                    _ => false,
                });
        assert!(
            !has_popup_after_second,
            "popup should be gone after second dismissal"
        );
    }

    #[test]
    fn test_alts_weather_sync_to_sunny_day() {
        use ifengine::view::Object;

        let mut game = new();
        let view = game.view().expect("failed to render rainy_day");

        // The closure on alts! ran on render and set game.context.weather
        let weather = game.context.weather.clone();
        assert!(
            weather == "sunny" || weather == "cloudy" || weather == "rainy",
            "weather should be one of the alternatives, got: {weather}"
        );

        // Find the "tomorrow" link to sunny_day
        let mut tomorrow_action = None;
        for obj in &view.inner {
            if let Object::Paragraph(line, _) = &obj.object {
                for span in &line.spans {
                    if span.content == "tomorrow" {
                        tomorrow_action = span.action.clone().take();
                    }
                }
            }
        }
        let tomorrow_action = tomorrow_action.expect("must find tomorrow link");
        game.inner
            .handle_action(tomorrow_action)
            .expect("navigate to sunny_day");

        let sunny_view = game.view().expect("failed to render sunny_day");
        assert!(sunny_view.pageid.0.ends_with("sunny_day"));

        // First paragraph of sunny_day must display the exact weather string from state
        let Object::Paragraph(p, _) = &sunny_view.inner[0].object else {
            panic!("first object in sunny_day must be Paragraph");
        };
        assert_eq!(p.text(), weather);
    }

    #[cfg(feature = "serde")]
    #[test]
    fn test_game_serialization() {
        let mut game = new();
        let _ = game.view().expect("view should render");
        game.context.miles = 42;
        game.context.job = Some("Pilot".into());

        // Print all registered pages in the inventory
        println!("--- Registered Pages ---");
        for page in ifengine::inventory::iter::<ifengine::core::RegisteredPage> {
            println!("Registered page: {}", page.id);
        }

        // 1. bincode
        let bincode_bytes = bincode::serialize(&game).expect("bincode serialize failed");
        println!("Bincode size: {} bytes", bincode_bytes.len());
        let mut deserialized_bincode: Game =
            bincode::deserialize(&bincode_bytes).expect("bincode deserialize failed");
        assert_eq!(deserialized_bincode.context.miles, 42);
        let bincode_view = deserialized_bincode
            .view()
            .expect("deserialized_bincode should render view directly");
        assert!(bincode_view.pageid.0.ends_with("rainy_day"));

        // 3. postcard
        let postcard_bytes = postcard::to_allocvec(&game).expect("postcard serialize failed");
        println!("Postcard size: {} bytes", postcard_bytes.len());
        let mut deserialized_postcard: Game =
            postcard::from_bytes(&postcard_bytes).expect("postcard deserialize failed");
        assert_eq!(deserialized_postcard.context.miles, 42);
        let postcard_view = deserialized_postcard
            .view()
            .expect("deserialized_postcard should render view directly");
        assert!(postcard_view.pageid.0.ends_with("rainy_day"));
    }
}
