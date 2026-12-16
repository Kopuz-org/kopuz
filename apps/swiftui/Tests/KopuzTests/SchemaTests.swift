import KopuzProto
import Testing
@testable import Kopuz

@Test func schemaIgnoresSecretPrefillUntilTheUserAnswers() {
    let password = FieldSpec.with { $0.key = "secret"; $0.value = "ignored"; $0.kind.tag = .secret }
    var answers = FormAnswers([password])
    #expect(answers["secret"].isEmpty)
    #expect(answers.fieldValues([password], secrets: true).isEmpty)
    answers["secret"] = "typed"
    #expect(answers.fieldValues([password], secrets: true).first?.value == "typed")
}

@Test func schemaMatchesManagedKeysByTheirWireName() {
    let field = FieldSpec.with { $0.configKey = "auto_fetch_covers" }
    #expect(field.matches(.autoFetchCovers))
    #expect(!field.matches(.coverFetchStrategy))
    #expect(!FieldSpec().matches(.autoFetchCovers))
}
