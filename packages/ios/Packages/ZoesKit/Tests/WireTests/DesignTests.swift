import Foundation
import Testing
@testable import Wire

@Suite("Design messages")
struct DesignTests {
    private func sent(_ message: ClientMessage) throws -> JSONValue {
        try JSONDecoder().decode(JSONValue.self, from: ClientFrame(id: "d", message).encoded())
    }

    @Test("a move to no folder sends folderId as null, a move to a folder sends its id")
    func moveFolderId() throws {
        let none = try sent(.designMove(.init(designIds: ["a"], folderId: nil, expectedCatalogVersion: 3)))
        #expect(none["folderId"] == .null)
        let some = try sent(.designMove(.init(designIds: ["a"], folderId: "f1", expectedCatalogVersion: 3)))
        #expect(some["folderId"] == .string("f1"))
    }

    @Test("a decoded move keeps an explicit null folderId as nil")
    func moveDecodesNull() throws {
        let frame = try ClientFrame.decode(Data(#"{"type":"design.move","id":"d","designIds":["a"],"folderId":null,"expectedCatalogVersion":1}"#.utf8))
        #expect(frame.message == .designMove(.init(designIds: ["a"], folderId: nil, expectedCatalogVersion: 1)))
    }

    @Test("a saved document goes out as base64")
    func saveDocument() throws {
        let value = try sent(.designSave(.init(designId: "a", expectedContentRev: 1, document: Data("<h1>Kyoto</h1>".utf8))))
        #expect(value["document"] == .string("PGgxPkt5b3RvPC9oMT4="))
    }

    @Test("an ack with no design fields is a plain ack, one with some carries them")
    func ackSplit() throws {
        #expect(try ServerFrame.decode(Data(#"{"type":"ack","id":"a"}"#.utf8)).message == .ack)
        let frame = try ServerFrame.decode(Data(#"{"type":"ack","id":"a","designId":"d1","contentRev":2,"catalogVersion":9}"#.utf8))
        #expect(frame.message == .designAck(.init(designId: "d1", contentRev: 2, catalogVersion: 9)))
    }

    @Test("a design with no project or folder encodes both as null")
    func summaryNulls() throws {
        let design = DesignSummary(id: "d", title: "t", contentRev: 1, originHostId: "h", createdAt: 1, updatedAt: 1)
        let value = try JSONDecoder().decode(JSONValue.self, from: JSONEncoder().encode(design))
        #expect(value["projectId"] == .null)
        #expect(value["folderId"] == .null)
    }
}
