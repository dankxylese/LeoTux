//! The four constant-cost shadow trace replacements count the local-shadow denoise records
//! from the ballot taken before the first-lane branch. A `WaveActiveBallot` placed after the
//! branch is copied into both arms by dxc -O3, so each arm's lanes ballot alone and the
//! wave's last reserved record is never written. These tests pin the alias to the
//! pre-branch ballot at both sites of each file.

/// (file, [(pre-branch ballot variable, its mask argument, later variable)]).
const FILES: [(&str, [(&str, &str, &str); 2]); 4] = [
    (
        include_str!("../../../shaders/replace/002e93a6cc2aa355.compute.hlsl"),
        [("_17685", "_17684", "_17706"), ("_17750", "_17749", "_17769")],
    ),
    (
        include_str!("../../../shaders/replace/0e64f14fae060d04.compute.hlsl"),
        [("_19379", "_19378", "_19400"), ("_19447", "_19446", "_19466")],
    ),
    (
        include_str!("../../../shaders/replace/96ccb14ef981fd85.compute.hlsl"),
        [("_22449", "_22448", "_22470"), ("_22517", "_22516", "_22536")],
    ),
    (
        include_str!("../../../shaders/replace/dbdbf36298727135.compute.hlsl"),
        [("_33431", "_33430", "_33460"), ("_33515", "_33514", "_33546")],
    ),
];

#[test]
fn the_denoise_ballot_is_the_one_taken_before_the_branch() {
    for (source, sites) in FILES {
        for (pre, arg, later) in sites {
            let taken = format!("uint4 {pre} = WaveActiveBallot({arg});");
            let reused = format!("uint4 {later} = {pre};");
            let second = format!("uint4 {later} = WaveActiveBallot({arg});");
            assert!(source.contains(&taken), "missing pre-branch ballot: {taken}");
            assert!(source.contains(&reused), "missing pre-branch ballot reuse: {reused}");
            assert!(
                !source.contains(&second),
                "second WaveActiveBallot after the branch: {second}"
            );
            let before = source.find(&taken).expect("pre-branch ballot");
            let after = source.find(&reused).expect("reuse");
            assert!(before < after, "{later} reuses {pre} before {pre} is taken");
        }
    }
}
