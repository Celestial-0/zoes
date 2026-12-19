import Foundation

public struct DesignFolder: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    public var name: String
    /// Unix milliseconds.
    public var createdAt: Int
    public init(id: String, name: String, createdAt: Int) {
        self.id = id
        self.name = name
        self.createdAt = createdAt
    }
}

/// A design without its document.
public struct DesignSummary: Codable, Hashable, Sendable, Identifiable {
    public var id: String
    /// Nil once its project was removed.
    public var projectId: String?
    /// Nil when it is in no folder.
    public var folderId: String?
    public var title: String
    public var contentRev: Int
    public var originHostId: String
    /// Unix milliseconds.
    public var createdAt: Int
    public var updatedAt: Int
    public init(
        id: String, projectId: String? = nil, folderId: String? = nil, title: String, contentRev: Int, originHostId: String, createdAt: Int,
        updatedAt: Int
    ) {
        self.id = id
        self.projectId = projectId
        self.folderId = folderId
        self.title = title
        self.contentRev = contentRev
        self.originHostId = originHostId
        self.createdAt = createdAt
        self.updatedAt = updatedAt
    }

    private enum CodingKeys: String, CodingKey {
        case id, projectId, folderId, title, contentRev, originHostId, createdAt, updatedAt
    }

    /// pocketd always sends `projectId` and `folderId`, null included.
    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(id, forKey: .id)
        try c.encode(projectId, forKey: .projectId)
        try c.encode(folderId, forKey: .folderId)
        try c.encode(title, forKey: .title)
        try c.encode(contentRev, forKey: .contentRev)
        try c.encode(originHostId, forKey: .originHostId)
        try c.encode(createdAt, forKey: .createdAt)
        try c.encode(updatedAt, forKey: .updatedAt)
    }
}

/// Answers design.list: every folder and a page of designs.
public struct DesignList: Codable, Hashable, Sendable {
    public var catalogVersion: Int
    public var folders: [DesignFolder]
    public var designs: [DesignSummary]
    /// Absent on the last page.
    public var nextCursor: String?
    public init(catalogVersion: Int, folders: [DesignFolder], designs: [DesignSummary], nextCursor: String? = nil) {
        self.catalogVersion = catalogVersion
        self.folders = folders
        self.designs = designs
        self.nextCursor = nextCursor
    }
}

/// Answers design.get. `document` is the HTML, base64 on the wire.
public struct DesignGet: Codable, Hashable, Sendable {
    public var design: DesignSummary
    public var document: Data
    public init(design: DesignSummary, document: Data) {
        self.design = design
        self.document = document
    }
}

/// Sent to owner connections after a commit. `designId` and `contentRev` are set only when a design's content changed.
public struct DesignChanged: Codable, Hashable, Sendable {
    public var catalogVersion: Int
    public var designId: String?
    public var contentRev: Int?
    public init(catalogVersion: Int, designId: String? = nil, contentRev: Int? = nil) {
        self.catalogVersion = catalogVersion
        self.designId = designId
        self.contentRev = contentRev
    }
}

/// An ack that carries what a design verb wrote. One that carries none is `ServerMessage.ack`.
public struct DesignAck: Codable, Hashable, Sendable {
    public var designId: String?
    public var folderId: String?
    public var contentRev: Int?
    public var catalogVersion: Int?
    public init(designId: String? = nil, folderId: String? = nil, contentRev: Int? = nil, catalogVersion: Int? = nil) {
        self.designId = designId
        self.folderId = folderId
        self.contentRev = contentRev
        self.catalogVersion = catalogVersion
    }

    var isEmpty: Bool { self == DesignAck() }
}

extension ClientMessage {
    public struct DesignList: Codable, Hashable, Sendable {
        /// The `nextCursor` of the page before; absent is the first page.
        public var cursor: String?
        public init(cursor: String? = nil) { self.cursor = cursor }
    }

    public struct DesignRef: Codable, Hashable, Sendable {
        public var designId: String
        public init(designId: String) { self.designId = designId }
    }

    /// Files the page an agent's html_render call made.
    public struct DesignImport: Codable, Hashable, Sendable {
        public var agentId: String
        public var callId: String
        public init(agentId: String, callId: String) {
            self.agentId = agentId
            self.callId = callId
        }
    }

    public struct DesignSave: Codable, Hashable, Sendable {
        public var designId: String
        public var expectedContentRev: Int
        /// The HTML, base64 on the wire.
        public var document: Data
        public init(designId: String, expectedContentRev: Int, document: Data) {
            self.designId = designId
            self.expectedContentRev = expectedContentRev
            self.document = document
        }
    }

    public struct DesignFolderCreate: Codable, Hashable, Sendable {
        /// Picked by the sender, so a retry creates one folder.
        public var createId: String
        public var name: String
        public var expectedCatalogVersion: Int
        /// Designs to file in it.
        public var designIds: [String]?
        public init(createId: String, name: String, expectedCatalogVersion: Int, designIds: [String]? = nil) {
            self.createId = createId
            self.name = name
            self.expectedCatalogVersion = expectedCatalogVersion
            self.designIds = designIds
        }
    }

    public struct DesignFolderRename: Codable, Hashable, Sendable {
        public var folderId: String
        public var name: String
        public var expectedCatalogVersion: Int
        public init(folderId: String, name: String, expectedCatalogVersion: Int) {
            self.folderId = folderId
            self.name = name
            self.expectedCatalogVersion = expectedCatalogVersion
        }
    }

    public struct DesignFolderDelete: Codable, Hashable, Sendable {
        public var folderId: String
        public var expectedCatalogVersion: Int
        public init(folderId: String, expectedCatalogVersion: Int) {
            self.folderId = folderId
            self.expectedCatalogVersion = expectedCatalogVersion
        }
    }

    public struct DesignMove: Codable, Hashable, Sendable {
        public var designIds: [String]
        /// Nil files them in no folder.
        public var folderId: String?
        public var expectedCatalogVersion: Int
        public init(designIds: [String], folderId: String?, expectedCatalogVersion: Int) {
            self.designIds = designIds
            self.folderId = folderId
            self.expectedCatalogVersion = expectedCatalogVersion
        }

        private enum CodingKeys: String, CodingKey { case designIds, folderId, expectedCatalogVersion }

        /// pocketd refuses a move without `folderId`; null is "no folder".
        public func encode(to encoder: any Encoder) throws {
            var c = encoder.container(keyedBy: CodingKeys.self)
            try c.encode(designIds, forKey: .designIds)
            try c.encode(folderId, forKey: .folderId)
            try c.encode(expectedCatalogVersion, forKey: .expectedCatalogVersion)
        }
    }
}
