    use super::{PINCH_STEP, pinch_steps};

    /// Issue 2858: a pinch that spreads by a step's worth or more zooms in by that many sizes; a small one banks.
    #[test]
    fn a_spread_of_one_step_makes_one_size_step_and_a_small_one_banks() {
        let (steps, rest) = pinch_steps(0.0, PINCH_STEP);
        assert_eq!(steps, vec![1]);
        assert!(rest.abs() < 1e-6, "{rest}");
        let (steps, rest) = pinch_steps(0.0, PINCH_STEP / 2.0);
        assert!(steps.is_empty(), "{steps:?}");
        assert!((rest - PINCH_STEP / 2.0).abs() < 1e-6, "{rest}");
        // and the banked half plus another half makes the step
        let (steps, rest) = pinch_steps(rest, PINCH_STEP / 2.0);
        assert_eq!(steps, vec![1]);
        assert!(rest.abs() < 1e-6, "{rest}");
    }

    /// Issue 2858: pinching in (toward a smaller size) is the mirror image.
    #[test]
    fn a_pinch_in_is_the_mirror_image() {
        let (steps, rest) = pinch_steps(0.0, -PINCH_STEP * 2.5);
        assert_eq!(steps, vec![-1, -1]);
        assert!((rest + PINCH_STEP / 2.0).abs() < 1e-6, "{rest}");
    }

    /// Issue 2858: the remainder is always under one step, so a pinch that runs past the largest size banks no credit
    /// the next pinch back has to work off: one step back in undoes one size step.
    #[test]
    fn the_remainder_stays_under_one_step() {
        let (steps, rest) = pinch_steps(0.0, PINCH_STEP * 2.5);
        assert_eq!(steps, vec![1, 1]);
        assert!(rest.abs() < PINCH_STEP, "{rest}");
        // +2.5 steps banked 0.06; pinching back by 0.6 of a step only crosses zero, so no size step yet --
        // and one more step back crosses the threshold the other way.
        let (steps, rest) = pinch_steps(rest, -PINCH_STEP * 0.6);
        assert!(steps.is_empty(), "{steps:?}");
        assert!((rest + PINCH_STEP * 0.1).abs() < 1e-6, "{rest}");
        let (steps, _) = pinch_steps(rest, -PINCH_STEP);
        assert_eq!(steps, vec![-1]);
    }
