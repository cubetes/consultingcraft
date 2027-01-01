using System.Diagnostics;
using DocumentFormat.OpenXml;
using DocumentFormat.OpenXml.Packaging;
using DocumentFormat.OpenXml.Validation;

namespace ConsultingCraft.ValidatorCli;

internal sealed record ValidationErrorDetail(
    string ErrorType,
    string PartUri,
    string XPath,
    string Description);

internal sealed record FileValidationResult(
    string FilePath,
    string DisplayName,
    int ErrorCount,
    long ElapsedMs,
    IReadOnlyList<ValidationErrorDetail> Errors,
    string? FatalError = null);

internal static class Program
{
    private const string DefaultTarget = "artifacts/fixtures";

    public static int Main(string[] args)
    {
        var targetArg = args.Length > 0 ? args[0] : DefaultTarget;
        var resolvedPath = Path.GetFullPath(targetArg);

        var files = DiscoverPptxFiles(resolvedPath);
        if (files is null)
        {
            Console.Error.WriteLine($"Error: Path not found: {resolvedPath}");
            return 2;
        }

        if (files.Count == 0)
        {
            Console.Error.WriteLine($"Error: No .pptx files found at: {resolvedPath}");
            return 2;
        }

        var validator = new OpenXmlValidator(FileFormatVersions.Microsoft365);
        var results = new List<FileValidationResult>(files.Count);
        var baseDir = Directory.Exists(resolvedPath)
            ? resolvedPath
            : Path.GetDirectoryName(resolvedPath) ?? Directory.GetCurrentDirectory();

        Console.WriteLine($"ConsultingCraft OpenXmlValidator (FileFormatVersions.Microsoft365)");
        Console.WriteLine($"Target: {resolvedPath} ({files.Count} file{(files.Count == 1 ? "" : "s")})");
        Console.WriteLine();

        foreach (var file in files)
        {
            var displayName = Path.GetRelativePath(baseDir, file);
            var sw = Stopwatch.StartNew();
            try
            {
                var errors = ValidateFile(file, validator);
                sw.Stop();
                results.Add(new FileValidationResult(file, displayName, errors.Count, sw.ElapsedMilliseconds, errors));
            }
            catch (Exception ex)
            {
                sw.Stop();
                results.Add(new FileValidationResult(
                    file,
                    displayName,
                    ErrorCount: 1,
                    sw.ElapsedMilliseconds,
                    Errors: [],
                    FatalError: $"{ex.GetType().Name}: {ex.Message}"));
            }
        }

        PrintSummaryTable(results);

        var failed = results.Where(r => r.ErrorCount > 0 || r.FatalError is not null).ToList();
        if (failed.Count > 0)
        {
            Console.WriteLine();
            PrintDetailedErrors(failed);
            Console.WriteLine();
            Console.WriteLine($"FAILED: {failed.Count}/{results.Count} file(s) contain OpenXML validation errors.");
            return 1;
        }

        Console.WriteLine();
        Console.WriteLine($"PASSED: All {results.Count}/{results.Count} file(s) validated with 0 errors.");
        return 0;
    }

    private static List<ValidationErrorDetail> ValidateFile(string file, OpenXmlValidator validator)
    {
        var ext = Path.GetExtension(file);
        using var stream = File.Open(file, FileMode.Open, FileAccess.Read, FileShare.Read);

        if (ext.Equals(".xlam", StringComparison.OrdinalIgnoreCase)
            || ext.Equals(".xlsx", StringComparison.OrdinalIgnoreCase)
            || ext.Equals(".xlsm", StringComparison.OrdinalIgnoreCase))
        {
            using var spreadsheetDoc = SpreadsheetDocument.Open(stream, false);
            return CollectErrors(validator, spreadsheetDoc, partPrefix: null);
        }

        using var presDoc = PresentationDocument.Open(stream, false);
        var errors = CollectErrors(validator, presDoc, partPrefix: null);
        ValidateEmbeddedWorkbooks(presDoc, validator, errors);
        return errors;
    }

    private static List<ValidationErrorDetail> CollectErrors(
        OpenXmlValidator validator,
        OpenXmlPackage package,
        string? partPrefix)
    {
        var rawErrors = validator.Validate(package).ToList();
        if (validator.MaxNumberOfErrors > 0 && rawErrors.Count >= validator.MaxNumberOfErrors)
        {
            var scope = partPrefix is null ? "document" : partPrefix;
            Console.Error.WriteLine(
                $"WARNING: error output truncated at MaxNumberOfErrors ({validator.MaxNumberOfErrors}) for {scope}");
        }

        return rawErrors
            .Select(err =>
            {
                var uri = err.Part?.Uri?.ToString() ?? "<none>";
                return new ValidationErrorDetail(
                    ErrorType: err.ErrorType.ToString(),
                    PartUri: partPrefix is null ? uri : $"{partPrefix} {uri}",
                    XPath: err.Path?.XPath ?? "<none>",
                    Description: err.Description);
            })
            .ToList();
    }

    private static void ValidateEmbeddedWorkbooks(
        PresentationDocument presDoc,
        OpenXmlValidator validator,
        List<ValidationErrorDetail> errors)
    {
        var slideParts = presDoc.PresentationPart?.SlideParts;
        if (slideParts is null)
        {
            return;
        }

        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var slidePart in slideParts)
        {
            var candidates = slidePart.EmbeddedPackageParts
                .Concat(slidePart.ChartParts.SelectMany(c => c.EmbeddedPackageParts));

            foreach (var part in candidates)
            {
                var uri = part.Uri.OriginalString;
                if (!uri.EndsWith(".xlsx", StringComparison.OrdinalIgnoreCase) || !seen.Add(uri))
                {
                    continue;
                }

                var prefix = $"[embedded:{part.Uri}]";
                try
                {
                    using var embeddedStream = part.GetStream(FileMode.Open, FileAccess.Read);
                    using var workbookDoc = SpreadsheetDocument.Open(embeddedStream, false);
                    errors.AddRange(CollectErrors(validator, workbookDoc, prefix));
                }
                catch (Exception ex)
                {
                    errors.Add(new ValidationErrorDetail(
                        ErrorType: "PackageError",
                        PartUri: prefix,
                        XPath: "<none>",
                        Description: $"{ex.GetType().Name}: {ex.Message}"));
                }
            }
        }
    }

    private static List<string>? DiscoverPptxFiles(string fullPath)
    {
        if (File.Exists(fullPath))
        {
            return [fullPath];
        }

        if (Directory.Exists(fullPath))
        {
            return Directory
                .EnumerateFiles(fullPath, "*.pptx", SearchOption.AllDirectories)
                .OrderBy(p => p, StringComparer.OrdinalIgnoreCase)
                .ToList();
        }

        return null;
    }

    private static void PrintSummaryTable(IReadOnlyList<FileValidationResult> results)
    {
        var nameWidth = Math.Max("FILE".Length, results.Max(r => r.DisplayName.Length));
        var header = $"{"STATUS",-6}  {"ERRORS",6}  {"TIME",7}  {"FILE".PadRight(nameWidth)}";
        var rule = new string('-', header.Length);

        Console.WriteLine(header);
        Console.WriteLine(rule);

        foreach (var result in results)
        {
            var status = (result.ErrorCount == 0 && result.FatalError is null) ? "PASS" : "FAIL";
            var timeStr = $"{result.ElapsedMs}ms";
            Console.WriteLine($"{status,-6}  {result.ErrorCount,6}  {timeStr,7}  {result.DisplayName}");
        }

        Console.WriteLine(rule);
        var totalErrors = results.Sum(r => r.ErrorCount);
        var totalMs = results.Sum(r => r.ElapsedMs);
        Console.WriteLine($"{"TOTAL",-6}  {totalErrors,6}  {totalMs + "ms",7}  {results.Count} file(s)");
    }

    private static void PrintDetailedErrors(IReadOnlyList<FileValidationResult> failedResults)
    {
        Console.WriteLine("=== VALIDATION ERROR DETAILS ===");
        foreach (var result in failedResults)
        {
            Console.WriteLine();
            Console.WriteLine($"[{result.DisplayName}]");
            if (result.FatalError is not null)
            {
                Console.WriteLine($"  Fatal: {result.FatalError}");
                continue;
            }

            for (var i = 0; i < result.Errors.Count; i++)
            {
                var err = result.Errors[i];
                Console.WriteLine($"  #{i + 1} ErrorType: {err.ErrorType}");
                Console.WriteLine($"     Part.Uri:    {err.PartUri}");
                Console.WriteLine($"     Path.XPath:  {err.XPath}");
                Console.WriteLine($"     Description: {err.Description}");
            }
        }
    }
}
