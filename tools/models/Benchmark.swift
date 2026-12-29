import Foundation
import CoreML

@main
struct CivilityBench {
    static func main() throws {
        let args=CommandLine.arguments
        guard args.count==5, let loops=Int(args[4]), loops>0 else {throw CivilityError.input}
        let root=URL(fileURLWithPath:args[1])
        let fixtures=try String(contentsOfFile:args[2],encoding:.utf8).split(separator:"\n").map{String($0)}
        let units:MLComputeUnits
        switch args[3] {
        case "ane": units = .cpuAndNeuralEngine
        case "cpu": units = .cpuOnly
        case "all": units = .all
        case "gpu": units = .cpuAndGPU
        default: throw CivilityError.input
        }
        func clock()->Double {Double(DispatchTime.now().uptimeNanoseconds)/1_000_000}
        let start=clock()
        let scanner=try CivilityScanner(root,units:units)
        let loaded=clock()-start
        var times=[[Double]](), scores=[[Double]]()
        for run in 0..<loops {
            var row=[Double]()
            for text in fixtures {
                let t=clock()
                let result=try autoreleasepool {try scanner.scores(text)}
                row.append(clock()-t)
                if run==0 {scores.append(result)}
            }
            times.append(row)
        }
        let report:[String:Any]=["load_ms":loaded, "samples_ms":times, "scores":scores]
        FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject:report,options:[.sortedKeys]))
    }
}
