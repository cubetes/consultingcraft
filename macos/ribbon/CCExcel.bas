Attribute VB_Name = "CCExcel"
Option Explicit

Private Declare PtrSafe Function CC_NativeXlAutoOpen Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_xl_auto_open" (ByVal app As Object) As Long
Private Declare PtrSafe Sub CC_NativeXlAutoClose Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_xl_auto_close" ()
Private Declare PtrSafe Function CC_NativeXlRibbonAction Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_xl_ribbon_action" (ByVal controlId As String, ByRef units As Integer, ByVal room As Long) As Long
Private Declare PtrSafe Sub CC_NativeXlChanged Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_xl_workbook_changed" (ByVal book As Object)
Private Declare PtrSafe Sub CC_NativeXlClosing Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_xl_workbook_closing" (ByVal book As Object)
Private Declare PtrSafe Function CC_NativeXlTcRound Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_xl_tcround" (ByRef values As Double, ByVal rowCount As Long, ByVal colCount As Long, ByVal digits As Long, ByRef rounded As Double) As Long

Private CC_IsOn As Boolean

Public Sub Auto_Open()
    On Error Resume Next
    ' Without the library it stays off.
    CC_IsOn = (CC_NativeXlAutoOpen(Application) = 1)
    If CC_IsOn Then ThisWorkbook.CC_Watch
End Sub

Public Sub Auto_Close()
    On Error Resume Next
    ThisWorkbook.CC_Unwatch
    CC_NativeXlAutoClose
End Sub

Public Sub CC_XlOnRibbonAction(ByVal control As Object)
    On Error Resume Next
    Dim units(0 To 511) As Integer
    Dim used As Long
    Dim i As Long
    Dim message As String
    If Not CC_IsOn Then
        MsgBox "ConsultingCraft is not running, so its buttons do nothing. Excel itself works as usual. Open Excel again to try once more.", vbExclamation, "ConsultingCraft"
        Exit Sub
    End If
    ' What comes back is what went wrong, letter by letter so that no accent gets lost.
    used = CC_NativeXlRibbonAction(CStr(control.Id), units(0), 512)
    For i = 0 To used - 1
        message = message & ChrW(units(i))
    Next
    If used > 0 Then MsgBox message, vbExclamation, "ConsultingCraft"
End Sub

Public Sub CC_Changed(ByVal book As Object)
    On Error Resume Next
    CC_NativeXlChanged book
End Sub

Public Sub CC_Closing(ByVal book As Object)
    On Error Resume Next
    CC_NativeXlClosing book
End Sub

' Rounds a range so that its totals still add up: a row or a column keeps its sum, a table the sums of
' its rows and of its columns. The math is in the library.
Public Function TCROUND(ByVal values As Range, Optional ByVal num_digits As Long = 0) As Variant
    On Error GoTo Failed
    Dim rowCount As Long
    Dim colCount As Long
    Dim r As Long
    Dim c As Long
    Dim at As Long
    Dim grid As Variant
    Dim numbers() As Double
    Dim rounded() As Double
    Dim result() As Variant
    If values.Areas.Count <> 1 Then GoTo Failed
    rowCount = values.Rows.Count
    colCount = values.Columns.Count
    ' Whole columns would take minutes.
    If rowCount * CDbl(colCount) > 100000 Then GoTo Failed
    If rowCount = 1 And colCount = 1 Then
        ReDim grid(1 To 1, 1 To 1)
        grid(1, 1) = values.Value2
    Else
        grid = values.Value2
    End If
    ReDim numbers(0 To rowCount * colCount - 1)
    ReDim rounded(0 To rowCount * colCount - 1)
    For r = 1 To rowCount
        For c = 1 To colCount
            If IsError(grid(r, c)) Then
                TCROUND = grid(r, c)
                Exit Function
            End If
            If VarType(grid(r, c)) = vbDouble Then numbers(at) = grid(r, c)
            at = at + 1
        Next
    Next
    If CC_NativeXlTcRound(numbers(0), rowCount, colCount, num_digits, rounded(0)) <> 1 Then GoTo Failed
    ReDim result(1 To rowCount, 1 To colCount)
    at = 0
    For r = 1 To rowCount
        For c = 1 To colCount
            If VarType(grid(r, c)) = vbDouble Then
                result(r, c) = rounded(at)
            ElseIf IsEmpty(grid(r, c)) Then
                result(r, c) = ""
            Else
                result(r, c) = grid(r, c)
            End If
            at = at + 1
        Next
    Next
    TCROUND = result
    Exit Function
Failed:
    TCROUND = CVErr(xlErrValue)
End Function
