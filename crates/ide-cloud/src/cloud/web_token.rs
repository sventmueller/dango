//! The web auth token a server without CloudKit, such as a Linux one, reaches this account's private database with
//! through CloudKit Web Services (E298).

use block2::RcBlock;
use objc2::AnyThread;
use objc2_cloud_kit::CKFetchWebAuthTokenOperation;
use objc2_foundation::{NSError, NSString};

use super::Cloud;
use super::run::{promptly, text_of};
use crate::Once;

impl Cloud {
    /// A web auth token of the signed-in account for the container's API token `api_token`, which must be the one of
    /// the CloudKit environment this app runs in.
    pub fn fetch_web_auth_token(&self, api_token: &str, done: impl FnOnce(Result<String, String>) + Send + 'static) {
        // SAFETY: the token is a valid NSString; the operation is freshly allocated.
        let operation = unsafe {
            CKFetchWebAuthTokenOperation::initWithAPIToken(
                CKFetchWebAuthTokenOperation::alloc(),
                &NSString::from_str(api_token),
            )
        };
        promptly(&operation);
        let (cloud, done) = (self.clone(), Once::new(done));
        let block = RcBlock::new(move |token: *mut NSString, error: *mut NSError| {
            // SAFETY: CloudKit passes nil or objects that stay valid for the call.
            let (token, error) = unsafe { (token.as_ref(), error.as_ref()) };
            cloud.finished(error);
            let result = match (token, error) {
                (_, Some(error)) => Err(text_of(error)),
                (Some(token), None) if token.length() > 0 => Ok(token.to_string()),
                _ => Err("CloudKit gave no web auth token".to_owned()),
            };
            if let Some(done) = done.take() {
                done(result);
            }
        });
        // SAFETY: the operation is not running yet; the block is copied and Send.
        unsafe { operation.setFetchWebAuthTokenCompletionBlock(Some(&block)) };
        self.add(&operation);
    }
}

#[cfg(test)]
mod tests {
    use std::ptr::null_mut;

    use objc2::rc::Retained;

    use super::*;
    use crate::cloud::tests::{answer, cloud, error, ptr, sent, waiting};

    /// What `fetch_web_auth_token` hands on when CloudKit answers `token` and `error`.
    fn fetched(token: Option<&str>, error: Option<Retained<NSError>>) -> Result<String, String> {
        let cloud = cloud();
        let (done, result) = waiting();
        cloud.fetch_web_auth_token("api", done);
        let operation = sent::<CKFetchWebAuthTokenOperation>(&cloud);
        // SAFETY: the request is only read.
        let api = unsafe { operation.APIToken() }.map(|token| token.to_string());
        assert_eq!(api.as_deref(), Some("api"));
        let token = token.map(NSString::from_str);
        // SAFETY: the request is only read.
        answer(&operation, unsafe { operation.fetchWebAuthTokenCompletionBlock() }).call((
            token.as_deref().map_or(null_mut(), ptr),
            error.as_deref().map_or(null_mut(), ptr),
        ));
        result.try_recv().expect("answered")
    }

    #[test]
    fn a_web_auth_token_comes_back_unless_cloudkit_gave_none() {
        assert_eq!(fetched(Some("token"), None), Ok("token".to_owned()));
        let none = Err("CloudKit gave no web auth token".to_owned());
        assert_eq!(fetched(Some(""), None), none);
        assert_eq!(fetched(None, None), none);
        assert_eq!(
            fetched(Some("token"), Some(error(9, "Not authenticated"))),
            Err("Not authenticated (code 9)".to_owned())
        );
    }
}
