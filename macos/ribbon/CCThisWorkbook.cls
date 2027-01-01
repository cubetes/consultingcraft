Attribute VB_Name = "ThisWorkbook"
Attribute VB_Base = "0{00020819-0000-0000-C000-000000000046}"
Attribute VB_GlobalNameSpace = False
Attribute VB_Creatable = False
Attribute VB_PredeclaredId = True
Attribute VB_Exposed = True
Attribute VB_TemplateDerived = False
Attribute VB_Customizable = True
Option Explicit

' Reading a workbook takes nothing away from Excel's Undo, writing to it would.
Private WithEvents CC_App As Application

Public Sub CC_Watch()
    Set CC_App = Application
End Sub

Public Sub CC_Unwatch()
    Set CC_App = Nothing
End Sub

Private Sub CC_App_SheetChange(ByVal Sh As Object, ByVal Target As Range)
    On Error Resume Next
    CC_Changed Sh.Parent
End Sub

Private Sub CC_App_SheetCalculate(ByVal Sh As Object)
    On Error Resume Next
    CC_Changed Sh.Parent
End Sub

Private Sub CC_App_WorkbookOpen(ByVal Wb As Workbook)
    On Error Resume Next
    CC_Changed Wb
End Sub

Private Sub CC_App_WorkbookBeforeSave(ByVal Wb As Workbook, ByVal SaveAsUI As Boolean, Cancel As Boolean)
    On Error Resume Next
    ' It may get another name, and then nothing would take the old one back.
    If SaveAsUI Then CC_Closing Wb
End Sub

Private Sub CC_App_WorkbookAfterSave(ByVal Wb As Workbook, ByVal Success As Boolean)
    On Error Resume Next
    CC_Changed Wb
End Sub

Private Sub CC_App_WorkbookBeforeClose(ByVal Wb As Workbook, Cancel As Boolean)
    On Error Resume Next
    CC_Closing Wb
End Sub
