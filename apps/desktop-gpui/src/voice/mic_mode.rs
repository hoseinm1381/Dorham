#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MicMode {
    #[default]
    Open,
    Push,
    Toggle,
}

impl MicMode {
    pub fn requires_hold(self) -> bool {
        self == Self::Push
    }

    // A held shortcut must never carry over to another channel. A transfer
    // takes its state from another device, so keep manual modes muted there.
    pub fn channel_muted(self, local: bool, transfer: Option<bool>) -> bool {
        match transfer {
            Some(remote) => remote || self != Self::Open,
            None => local || self.requires_hold(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MicMode::*;

    #[test]
    fn normal_joins_and_switches_preserve_the_local_choice() {
        for mode in [Open, Toggle] {
            for muted in [false, true] {
                assert_eq!(mode.channel_muted(muted, None), muted);
            }
            assert!(!mode.requires_hold());
        }
        assert!(Push.requires_hold());
        assert!(Push.channel_muted(false, None));
        assert!(Push.channel_muted(true, None));
    }

    #[test]
    fn transfers_keep_manual_modes_and_remote_mutes_safe() {
        for mode in [Push, Toggle] {
            assert!(mode.channel_muted(false, Some(false)));
        }
        assert!(!Open.channel_muted(true, Some(false)));
        assert!(Open.channel_muted(false, Some(true)));
    }
}
