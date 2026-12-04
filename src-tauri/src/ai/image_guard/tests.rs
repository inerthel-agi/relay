// No test here reaches a provider, Discord or Windows Credential Manager.
use super::*;

fn settings() -> AiSettings {
    AiSettings {
        image_guard: true,
        personal_data_relay: true,
        ..AiSettings::default()
    }
}

fn done(verdict: AiVerdict, categories: Vec<AiCategory>) -> AiAdvice {
    AiAdvice::Done {
        verdict,
        categories,
        reason: String::new(),
    }
}

#[test]
fn the_relay_scope_follows_the_type_of_image() {
    let settings = settings();
    // Photos, videos and unfinished scans by default; screenshots not.
    assert_eq!(wanted(&settings, false, true, false), (true, true));
    assert_eq!(wanted(&settings, false, false, false), (true, false));
    assert_eq!(wanted(&settings, false, false, true), (true, true));
    // GIFs and videos are checked by the image check only when asked.
    assert_eq!(wanted(&settings, true, false, false), (false, true));
    let animated = AiSettings {
        image_guard_animated: true,
        personal_data_relay: false,
        ..settings.clone()
    };
    assert_eq!(wanted(&animated, true, false, false), (true, false));
    let no_category = AiSettings {
        image_guard_categories: Vec::new(),
        ..settings
    };
    assert!(!wanted(&no_category, false, true, false).0);
}

#[test]
fn only_categories_turned_on_block() {
    let mut settings = settings();
    assert_eq!(
        free_hit(&settings, &[("violence", true)]),
        Some(Outcome::Block("ai_image_blocked_violence"))
    );
    assert_eq!(free_hit(&settings, &[("harassment", true)]), None);
    assert_eq!(
        paid_hit(&settings, &[AiCategory::Hate]),
        Some(ImageGuardCategory::Hate)
    );
    assert_eq!(
        paid_hit(&settings, &[AiCategory::Threat]),
        Some(ImageGuardCategory::Harassment)
    );
    assert_eq!(
        paid_hit(&settings, &[AiCategory::PersonalData, AiCategory::Other]),
        None
    );
    settings.image_guard_categories = vec![ImageGuardCategory::Spam];
    assert_eq!(
        free_hit(
            &settings,
            &[("sexual", true), ("violence", true), ("self_harm", false)]
        ),
        None
    );
    assert_eq!(paid_hit(&settings, &[AiCategory::Hate]), None);
    assert_eq!(
        paid_hit(&settings, &[AiCategory::Spam]),
        Some(ImageGuardCategory::Spam)
    );
}

#[test]
fn a_clear_problem_blocks_with_its_category_a_doubt_or_a_failure_holds() {
    let settings = settings();
    let hate = vec![AiCategory::Hate];
    assert_eq!(
        from_advice(
            &settings,
            true,
            false,
            &done(AiVerdict::ClearProblem, hate.clone())
        ),
        Some(Outcome::Block("ai_image_blocked_hate"))
    );
    assert_eq!(
        from_advice(
            &settings,
            true,
            false,
            &done(AiVerdict::Ambiguous, hate.clone())
        ),
        Some(Outcome::Hold(HOLD_DOUBT))
    );
    assert_eq!(
        from_advice(
            &settings,
            true,
            false,
            &done(AiVerdict::NoIssueSeen, hate.clone())
        ),
        None
    );
    // The relay alone never blocks: hate found there is not its job.
    assert_eq!(
        from_advice(&settings, false, true, &done(AiVerdict::ClearProblem, hate)),
        None
    );
    let address = vec![AiCategory::PersonalData];
    assert_eq!(
        from_advice(
            &settings,
            false,
            true,
            &done(AiVerdict::Ambiguous, address.clone())
        ),
        Some(Outcome::Hold(HOLD_PERSONAL_DATA))
    );
    assert_eq!(
        from_advice(
            &settings,
            true,
            false,
            &done(AiVerdict::ClearProblem, address)
        ),
        None
    );
    for failure in [
        AiAdvice::Failed {
            cause: AiError::DailyLimit,
        },
        AiAdvice::Failed {
            cause: AiError::NoProvider,
        },
        AiAdvice::NotSent {
            cause: NotSentCause::Unverified,
        },
    ] {
        assert_eq!(
            from_advice(&settings, true, true, &failure),
            Some(Outcome::Hold(HOLD_UNCHECKED))
        );
    }
}

#[test]
fn an_image_with_personal_data_is_held_and_never_sent() {
    // Found on this PC, before any request: said apart from what the AI saw.
    assert_eq!(
        not_sent(NotSentCause::PersonalData),
        Outcome::Hold(HOLD_NOT_SENT)
    );
    assert_eq!(
        not_sent(NotSentCause::Location),
        Outcome::Hold(HOLD_NOT_SENT)
    );
    assert_eq!(
        not_sent(NotSentCause::TooLarge),
        Outcome::Hold(HOLD_UNCHECKED)
    );
}

#[test]
fn only_an_unfinished_scan_can_be_settled_by_the_relay() {
    assert!(!scan_incomplete_only(&PrivacyReport::safe()));
    assert!(scan_incomplete_only(&PrivacyReport::suspicious(
        "scan_incomplete"
    )));
    let mut found = PrivacyReport::suspicious("scan_incomplete");
    found.merge(PrivacyReport::suspicious("email"));
    assert!(!scan_incomplete_only(&found));
}

#[tokio::test]
async fn nothing_is_checked_when_off_and_a_missing_image_is_held() {
    let report = PrivacyReport::safe();
    let candidate = |kind| Candidate {
        kind,
        url: "https://relay.invalid/image.png",
        proxy_url: "https://relay.invalid/image.png",
        bytes: None,
        report: &report,
        member: "1000000000000000001",
    };
    let off = AppConfig::default();
    assert_eq!(
        check(&off, candidate(MediaKind::Image), "en", false)
            .await
            .outcome,
        Outcome::Skip
    );
    let on = AppConfig {
        ai: AiSettings {
            provider: Some(crate::ai::AiProvider::OpenAi),
            ..settings()
        },
        ..AppConfig::default()
    };
    assert_eq!(
        check(&on, candidate(MediaKind::Audio), "en", false)
            .await
            .outcome,
        Outcome::Skip
    );
    // Not a Discord CDN link: nothing is downloaded, so it cannot be shown unchecked.
    assert_eq!(
        check(&on, candidate(MediaKind::Image), "en", false)
            .await
            .outcome,
        Outcome::Hold(HOLD_UNCHECKED)
    );
    // A Lottie sticker is not an image the providers read.
    let lottie = br#"{"v":"5.7.4","layers":[]}"#;
    let sticker = Candidate {
        bytes: Some(lottie),
        ..candidate(MediaKind::Image)
    };
    assert_eq!(
        check(&on, sticker, "en", false).await.outcome,
        Outcome::Skip
    );
}

#[test]
fn every_category_has_its_own_block_reason() {
    let reasons: std::collections::HashSet<_> =
        ImageGuardCategory::ALL.into_iter().map(blocked).collect();
    assert_eq!(reasons.len(), 6);
    assert!(
        reasons
            .iter()
            .all(|reason| reason.starts_with("ai_image_blocked_"))
    );
}

#[test]
fn personal_data_the_model_lists_holds_even_with_no_issue_seen() {
    let settings = settings();
    let address = vec![AiCategory::PersonalData];
    assert_eq!(
        from_advice(
            &settings,
            true,
            true,
            &done(AiVerdict::NoIssueSeen, address.clone())
        ),
        Some(Outcome::Hold(HOLD_PERSONAL_DATA))
    );
    // Without the relay, personal data is not the image check's job.
    assert_eq!(
        from_advice(
            &settings,
            true,
            false,
            &done(AiVerdict::NoIssueSeen, address)
        ),
        None
    );
    // Harmful and personal at once: the block wins.
    assert_eq!(
        from_advice(
            &settings,
            true,
            true,
            &done(
                AiVerdict::ClearProblem,
                vec![AiCategory::PersonalData, AiCategory::Hate]
            )
        ),
        Some(Outcome::Block("ai_image_blocked_hate"))
    );
    // A doubt still holds it, and never deletes it.
    assert_eq!(
        from_advice(
            &settings,
            true,
            true,
            &done(
                AiVerdict::Ambiguous,
                vec![AiCategory::PersonalData, AiCategory::Hate]
            )
        ),
        Some(Outcome::Hold(HOLD_DOUBT))
    );
}

#[test]
fn the_strongest_result_over_the_frames_wins() {
    let personal = Some(Outcome::Hold(HOLD_NOT_SENT));
    let hate = Some(Outcome::Block("ai_image_blocked_hate"));
    let unchecked = Some(Outcome::Hold(HOLD_UNCHECKED));
    // A personal frame first, a harmful frame next: blocked.
    let mut held = None;
    assert_eq!(fold_frame(&mut held, personal), None);
    assert_eq!(fold_frame(&mut held, None), None);
    assert_eq!(fold_frame(&mut held, hate), hate);
    // A failure stops the check and keeps the earlier hold.
    let mut held = None;
    assert_eq!(fold_frame(&mut held, personal), None);
    assert_eq!(fold_frame(&mut held, unchecked), personal);
    let mut held = None;
    assert_eq!(fold_frame(&mut held, unchecked), unchecked);
    // Nothing found on any frame: no result, the caller clears the media.
    let mut held = None;
    assert_eq!(fold_frame(&mut held, None), None);
    assert_eq!(held, None);
    // A doubt on one frame holds; a harmful later frame still blocks.
    let doubt = Some(Outcome::Hold(HOLD_DOUBT));
    let mut held = None;
    assert_eq!(fold_frame(&mut held, doubt), None);
    assert_eq!(fold_frame(&mut held, None), None);
    assert_eq!(held, doubt);
    assert_eq!(fold_frame(&mut held, hate), hate);
}

#[test]
fn a_free_filter_doubt_holds_unless_the_paid_model_blocks() {
    let settings = settings();
    // Flagged below the block score: held, not blocked.
    assert_eq!(
        free_hit(&settings, &[("sexual", false)]),
        Some(Outcome::Hold(HOLD_DOUBT))
    );
    // A sure group wins over a doubtful one, whatever their order.
    assert_eq!(
        free_hit(&settings, &[("sexual", false), ("violence", true)]),
        Some(Outcome::Block("ai_image_blocked_violence"))
    );
    let doubt = Some(Outcome::Hold(HOLD_DOUBT));
    let hate = Some(Outcome::Block("ai_image_blocked_hate"));
    assert_eq!(strongest(doubt, hate, false), hate);
    assert_eq!(strongest(doubt, None, false), doubt);
    assert_eq!(
        strongest(doubt, Some(Outcome::Hold(HOLD_UNCHECKED)), false),
        doubt
    );
    assert_eq!(strongest(None, None, false), None);
    assert_eq!(
        strongest(None, Some(Outcome::Hold(HOLD_PERSONAL_DATA)), false),
        Some(Outcome::Hold(HOLD_PERSONAL_DATA))
    );
}

#[test]
fn the_paid_model_settles_a_free_filter_doubt_only_when_it_saw_nothing_harmful() {
    let mut settings = settings();
    let doubt = Some(Outcome::Hold(HOLD_DOUBT));
    // Seen by the paid model, nothing harmful: the image passes.
    let clear = done(AiVerdict::NoIssueSeen, Vec::new());
    assert!(settles_doubt(&settings, &clear));
    assert_eq!(
        strongest(doubt, from_advice(&settings, true, true, &clear), true),
        None
    );
    // Personal data the model listed still holds it.
    let personal = done(AiVerdict::NoIssueSeen, vec![AiCategory::PersonalData]);
    assert!(settles_doubt(&settings, &personal));
    assert_eq!(
        strongest(doubt, from_advice(&settings, true, true, &personal), true),
        Some(Outcome::Hold(HOLD_PERSONAL_DATA))
    );
    // A harmful category turned on, even with no issue seen, keeps the doubt.
    for category in [
        AiCategory::Sexual,
        AiCategory::Violence,
        AiCategory::SelfHarm,
        AiCategory::Threat,
    ] {
        for verdict in [AiVerdict::NoIssueSeen, AiVerdict::Ambiguous] {
            assert!(!settles_doubt(&settings, &done(verdict, vec![category])));
        }
    }
    // An unsure answer that names nothing, or only "other", settles nothing.
    assert!(!settles_doubt(
        &settings,
        &done(AiVerdict::Ambiguous, Vec::new())
    ));
    assert!(!settles_doubt(
        &settings,
        &done(AiVerdict::ClearProblem, vec![AiCategory::Other])
    ));
    // The paid model did not answer: the doubt holds.
    for failure in [
        AiAdvice::Failed {
            cause: AiError::Timeout,
        },
        AiAdvice::NotSent {
            cause: NotSentCause::Unverified,
        },
    ] {
        assert!(!settles_doubt(&settings, &failure));
        assert_eq!(
            strongest(doubt, from_advice(&settings, true, true, &failure), false),
            doubt
        );
    }
    // Only a category the user turned off: nothing harmful among those on.
    let spam = done(AiVerdict::Ambiguous, vec![AiCategory::Spam]);
    assert!(!settles_doubt(&settings, &spam));
    settings
        .image_guard_categories
        .retain(|category| category.free());
    assert!(settles_doubt(&settings, &spam));
    // Graphic violence is a category of its own for the paid model.
    assert_eq!(
        paid_hit(&settings, &[AiCategory::Violence]),
        Some(ImageGuardCategory::Violence)
    );
}

#[test]
fn a_sexual_flag_of_the_free_filter_is_never_settled() {
    let mut settings = settings();
    assert!(flags_sexual(
        &settings,
        &[("violence", false), ("sexual", false)]
    ));
    assert!(!flags_sexual(&settings, &[("violence", false)]));
    // Sexual content turned off: its flag is not the image check's job.
    settings.image_guard_categories = vec![ImageGuardCategory::Violence];
    assert!(!flags_sexual(&settings, &[("sexual", false)]));
}

#[test]
fn a_clear_problem_without_a_category_is_held_never_shown() {
    let settings = settings();
    for categories in [
        Vec::new(),
        vec![AiCategory::Other],
        vec![AiCategory::Evasion, AiCategory::Other],
    ] {
        assert_eq!(
            from_advice(
                &settings,
                true,
                false,
                &done(AiVerdict::ClearProblem, categories.clone())
            ),
            Some(Outcome::Hold(HOLD_DOUBT))
        );
        // Without the image check, harmful content is not the relay's job.
        assert_eq!(
            from_advice(
                &settings,
                false,
                false,
                &done(AiVerdict::ClearProblem, categories)
            ),
            None
        );
    }
}

#[test]
fn without_an_openai_key_the_paid_model_checks_the_free_categories() {
    let mut settings = settings();
    // Every category on: the free filter runs only with its key.
    assert_eq!(requests(&settings, true, false, true), (true, true));
    assert_eq!(requests(&settings, true, false, false), (false, true));
    // Free categories alone: the paid request replaces the missing filter.
    settings.image_guard_categories = vec![ImageGuardCategory::Sexual];
    assert_eq!(requests(&settings, true, false, true), (true, false));
    assert_eq!(requests(&settings, true, false, false), (false, true));
    // Paid categories alone, or the relay alone: no free filter at all.
    settings.image_guard_categories = vec![ImageGuardCategory::Hate];
    assert_eq!(requests(&settings, true, false, false), (false, true));
    assert_eq!(requests(&settings, false, true, true), (false, true));
    assert_eq!(requests(&settings, false, false, true), (false, false));
}

#[test]
fn no_image_check_runs_with_the_assistant_off() {
    // The image options stay on when the user picks Off: nothing may be sent.
    let mut settings = settings();
    assert!(!active(&settings));
    settings.provider = Some(crate::ai::AiProvider::OpenAi);
    assert!(active(&settings));
    settings.image_guard = false;
    settings.personal_data_relay = false;
    assert!(!active(&settings));
}

#[test]
fn trusted_policy_is_optional_sexual_only_and_keeps_animation_opt_in() {
    let mut cfg = AppConfig {
        ai: AiSettings {
            provider: Some(super::super::AiProvider::Anthropic),
            image_guard: true,
            personal_data_relay: true,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(!for_trusted_author(&mut cfg.clone()));
    cfg.screen.check_trusted_images = true;
    let mut off = cfg.clone();
    off.ai.image_guard_categories = vec![ImageGuardCategory::Violence];
    assert!(!for_trusted_author(&mut off));
    assert!(for_trusted_author(&mut cfg));
    assert_eq!(cfg.ai.image_guard_categories, [ImageGuardCategory::Sexual]);
    assert!(!cfg.ai.personal_data_relay);
    assert_eq!(wanted(&cfg.ai, true, false, true), (false, false));
    cfg.ai.image_guard_animated = true;
    assert_eq!(wanted(&cfg.ai, true, false, true), (true, false));
    let image = AiImage {
        mime: "image/png",
        data: vec![0],
    };
    let request = paid_request(image, "fr", true);
    assert_eq!(
        request.schema["properties"]["categories"]["items"]["enum"],
        serde_json::json!(["sexual"])
    );
}
#[test]
fn accepted_frames_use_observed_maxima_and_qualitative_advice_has_no_numeric_score() {
    let first = ImageScores {
        sexual: Some(0.1),
        violence: Some(0.7),
        self_harm: None,
    };
    let second = ImageScores {
        sexual: Some(0.21),
        violence: None,
        self_harm: Some(0.0),
    };
    let result = aggregate(vec![(None, first), (None, second)], false);
    assert_eq!(result.outcome, Outcome::Clear);
    assert_eq!(
        result.scores,
        ImageScores {
            sexual: Some(0.21),
            violence: Some(0.7),
            self_harm: Some(0.0)
        }
    );
    let release = aggregate(vec![(None, ImageScores::default())], true);
    assert_eq!(release.outcome, Outcome::Release);
    assert_eq!(
        serde_json::to_value(release.scores).unwrap(),
        serde_json::json!({})
    );
}

#[test]
fn the_acceptance_trace_excludes_skipped_held_and_blocked_images() {
    assert_eq!(Outcome::Clear.accepted_trace(), Some("clear"));
    assert_eq!(Outcome::Release.accepted_trace(), Some("release"));
    for result in [
        Outcome::Skip,
        Outcome::Hold(HOLD_DOUBT),
        Outcome::Hold(HOLD_NOT_SENT),
        Outcome::Block("blocked"),
    ] {
        assert_eq!(result.accepted_trace(), None);
    }
    let settings = AiSettings {
        image_guard_categories: vec![ImageGuardCategory::Sexual],
        ..Default::default()
    };
    let seen = ImageScores {
        sexual: Some(0.0),
        violence: Some(0.6),
        self_harm: Some(0.2),
    };
    assert_eq!(
        seen.enabled_only(&settings),
        ImageScores {
            sexual: Some(0.0),
            ..Default::default()
        }
    );
}
