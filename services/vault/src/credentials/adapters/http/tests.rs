use schema::round_trip;

use super::*;

#[test]
fn the_credential_api_matches_its_contract() {
    round_trip::<CredentialRequestBody>("internal/credential/openapi.json", "CredentialRequest")
        .unwrap();
    round_trip::<CredentialBody>("internal/credential/openapi.json", "Credential").unwrap();
    round_trip::<ErrorBody>("internal/signed-request/openapi.json", "Error").unwrap();
}
