// Prints the pairing link in the QR code of the picture at the path given: the computer's
// Connect Device… as a check's window snapshot shows it (`compare-drawings.sh`).
//
// Usage: swift apps/ios/scripts/pairing-link.swift <window.png>
import CoreImage
import Foundation

let picture = URL(fileURLWithPath: CommandLine.arguments[1])
guard let image = CIImage(contentsOf: picture),
    let detector = CIDetector(
        ofType: CIDetectorTypeQRCode, context: nil,
        options: [CIDetectorAccuracy: CIDetectorAccuracyHigh])
else { exit(1) }
for case let code as CIQRCodeFeature in detector.features(in: image) {
    if let link = code.messageString, link.hasPrefix("northroom://pair") {
        print(link)
        exit(0)
    }
}
exit(2)
