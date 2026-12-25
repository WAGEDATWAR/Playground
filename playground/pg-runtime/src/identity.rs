//! What Playground is called outside itself: in the operating system's credential store and at Player2.
//!
//! **Do not change these values.** A player's keys are found by them, so a new name would lose every stored key.

use ob_ai::provider::KeyNames;

/// The service that keys are filed under in the credential store.
pub const KEYRING_SERVICE: &str = "Playground";

/// The names of the provider keys: `playground.ai.<provider>`.
pub const AI_KEYS: KeyNames = KeyNames::new("playground");

/// The client id registered with Player2 for this game (a public identifier, not a secret). Tools can
/// override it with `--client-id` or the `PG_PLAYER2_CLIENT_ID` environment variable.
pub const PLAYER2_CLIENT_ID: &str = "01a114aa-5569-7b98-96cc-949d6d32191d";

#[cfg(test)]
mod tests {
    use super::*;
    use ob_ai::provider::Provider;

    /// Written out on purpose, not built from the constants: these are on players' computers.
    #[test]
    fn stored_keys_stay_where_players_have_them() {
        assert_eq!(KEYRING_SERVICE, "Playground");
        assert_eq!(
            Provider::ALL.map(|p| AI_KEYS.of(p)),
            [
                "playground.ai.openai",
                "playground.ai.deepseek",
                "playground.ai.anthropic",
                "playground.ai.openrouter",
                "playground.ai.player2",
            ]
        );
    }
}
