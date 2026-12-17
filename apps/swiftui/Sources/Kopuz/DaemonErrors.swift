import GRPCCore
import KopuzProto

// Mirrors shared/proto/src/status.rs and shared/api/src/error.rs.
extension RPCError {
    var displayMessage: String {
        let detail = metadata[binaryValues: "grpc-status-details-bin"].first { _ in true }
            .flatMap { try? Kopuz_V1_ErrorDetail(serializedBytes: $0) }
        let code: Kopuz_V1_ErrorCode = switch self.code {
        case .invalidArgument: .invalidInput
        case .failedPrecondition: .sourceAuthExpired
        case .notFound: .notFound
        case .alreadyExists: .conflict
        case .unimplemented: .unsupported
        case .unavailable: cause == nil ? .sourceUnreachable : .daemonGone
        case .resourceExhausted: .sourceChallenged
        case .aborted: .sourceRefused
        case .permissionDenied: .itemUnavailable
        default: .internal
        }
        return Kopuz_V1_ErrorBody.with {
            $0.code = code
            $0.reason = detail?.reason ?? .unspecified
            $0.message = message.isEmpty ? String(describing: self.code) : message
        }.displayMessage
    }
}

extension Kopuz_V1_ErrorBody {
    var displayMessage: String {
        if let key = reason.messageKey { return fluent(key) }
        guard let key = code.messageKey else { return message }
        return fluent(key, ["detail": message])
    }
}

private extension Kopuz_V1_ErrorCode {
    var messageKey: String? {
        switch self {
        case .invalidInput: "error_code_invalid_input"
        case .notFound: "error_code_not_found"
        case .conflict: "error_code_conflict"
        case .sourceAuthExpired: "error_code_source_auth_expired"
        case .sourceUnreachable: "error_code_source_unreachable"
        case .daemonGone: "mac_service_unreachable"
        case .unsupported: "error_code_unsupported"
        case .internal: "error_code_internal"
        case .sourceChallenged: "error_code_source_challenged"
        case .sourceRefused: "error_code_source_refused"
        case .itemUnavailable: "error_code_item_unavailable"
        default: nil
        }
    }
}

private extension Kopuz_V1_ErrorReason {
    var messageKey: String? {
        switch self {
        case .settingLocked: "error_setting_locked"
        case .connectNotOffered: "error_connect_not_offered"
        case .apiKeyMissing: "error_api_key_missing"
        case .signInNotStarted: "error_sign_in_not_started"
        case .browserNotOpened: "error_browser_not_opened"
        case .signInTimedOut: "error_sign_in_timed_out"
        case .browserProfileGone: "error_browser_profile_gone"
        case .browserCookiesUnreadable: "error_browser_cookies_unreadable"
        case .browserOpen: "error_browser_open"
        case .browserProfileSignedOut: "error_browser_profile_signed_out"
        case .browserProfileNoToken: "error_browser_profile_no_token"
        case .integrationUnreachable: "error_integration_unreachable"
        case .credentialRejected: "error_credential_rejected"
        case .defaultSourceUndeletable: "error_default_source_undeletable"
        case .emptySourceFolder: "error_empty_source_folder"
        case .sourceNameRequired: "server_name_required"
        case .sourceFolderRequired: "folder_required"
        case .spotifyClientIDRequired: "spotify_client_id_required"
        case .appleMusicStorefrontRequired: "apple_music_storefront_required"
        case .appleMusicTokenRequired: "apple_music_token_required"
        case .invalidSmbURL: "invalid_smb_url"
        case .invalidServerURL: "invalid_server_url"
        case .networkDown: "error_network_down"
        case .offlineMode: "error_offline_mode"
        default: nil
        }
    }
}
