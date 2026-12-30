import Foundation

let limit = 3
typealias Rows = [Tide]

struct Tide: Named, Codable {
    let height: Double
    var hour = 0
    static let none = Tide(height: 0)
    var isHigh: Bool { height > 3 }
    init(height: Double) { self.height = height }
    mutating func move(by hours: Int, _ more: String...) throws -> Tide { self }
}

enum Water { case high, low(Double)
  case none }
protocol Named { var name: String { get } }
extension String { func shout() -> String { self } }
