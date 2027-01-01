Attribute VB_Name = "CCBootstrap"
Option Explicit

Private Declare PtrSafe Function CC_NativeAutoOpen Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_ppt_auto_open" (ByVal app As Object) As Long
Private Declare PtrSafe Sub CC_NativeAutoClose Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_ppt_auto_close" ()
Private Declare PtrSafe Sub CC_NativeRibbonLoad Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_ppt_ribbon_load" (ByVal ribbon As Object)
Private Declare PtrSafe Sub CC_NativeRibbonAction Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_ppt_ribbon_action" (ByVal controlId As String, ByVal control As Object)
Private Declare PtrSafe Function CC_NativeRibbonEnabled Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_ppt_ribbon_enabled" (ByVal controlId As String) As Long
Private Declare PtrSafe Function CC_NativeRibbonPressed Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_ppt_ribbon_pressed" (ByVal controlId As String) As Long
Private Declare PtrSafe Function CC_NativeRibbonVisible Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_ppt_ribbon_visible" (ByVal controlId As String) As Long
Private Declare PtrSafe Function CC_NativeRibbonLabel Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_ppt_ribbon_label" (ByVal controlId As String, ByRef units As Integer, ByVal room As Long) As Long
Private Declare PtrSafe Function CC_NativeCommandRepurpose Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_ppt_command_repurpose" (ByVal controlId As String, ByVal control As Object) As Long
Private Declare PtrSafe Sub CC_NativeContextMenuAction Lib "__CC_HOST_DYLIB_PATH__" Alias "cc_ppt_context_menu_action" (ByVal controlId As String, ByVal control As Object)

Private CC_IsOff As Boolean

Public Sub Auto_Open()
    Dim result As Long
    On Error Resume Next
    ' 1 is started, 2 is broken off last time. Without the library it stays 0.
    result = CC_NativeAutoOpen(Application)
    If result = 2 Then
        If MsgBox("ConsultingCraft did not finish starting last time. Start it now?", vbYesNo + vbQuestion, "ConsultingCraft") = vbYes Then
            result = CC_NativeAutoOpen(Application)
        End If
    End If
    CC_IsOff = (result <> 1)
    If result = 0 Then CC_TellOff
End Sub

Private Sub CC_TellOff()
    MsgBox "ConsultingCraft is not running, so its buttons do nothing. PowerPoint itself works as usual. Open PowerPoint again to try once more. If that does not help, an update of PowerPoint or a setting of your company can be the cause.", vbExclamation, "ConsultingCraft"
End Sub

Public Sub Auto_Close()
    On Error Resume Next
    CC_NativeAutoClose
End Sub

Public Sub CC_OnRibbonLoad(ByVal ribbon As Object)
    On Error Resume Next
    CC_NativeRibbonLoad ribbon
End Sub

Public Sub CC_OnRibbonAction(ByVal control As Object)
    On Error Resume Next
    If CC_IsOff Then
        CC_TellOff
        Exit Sub
    End If
    CC_NativeRibbonAction CStr(control.Id), control
End Sub

Public Sub CC_GetEnabled(ByVal control As Object, ByRef returnedVal As Variant)
    On Error Resume Next
    returnedVal = True
    returnedVal = (CC_NativeRibbonEnabled(CStr(control.Id)) <> 0)
End Sub

Public Sub CC_OnRibbonToggle(ByVal control As Object, ByVal pressed As Boolean)
    On Error Resume Next
    If CC_IsOff Then
        CC_TellOff
        Exit Sub
    End If
    CC_NativeRibbonAction CStr(control.Id), control
End Sub

Public Sub CC_GetPressed(ByVal control As Object, ByRef returnedVal As Variant)
    On Error Resume Next
    returnedVal = False
    returnedVal = (CC_NativeRibbonPressed(CStr(control.Id)) <> 0)
End Sub

Public Sub CC_GetVisible(ByVal control As Object, ByRef returnedVal As Variant)
    On Error Resume Next
    returnedVal = False
    returnedVal = (CC_NativeRibbonVisible(CStr(control.Id)) <> 0)
End Sub

Public Sub CC_GetLabel(ByVal control As Object, ByRef returnedVal As Variant)
    On Error Resume Next
    Dim units(0 To 79) As Integer
    Dim used As Long
    Dim i As Long
    Dim label As String
    returnedVal = ""
    ' Letter by letter: a string from the library would lose accents and emoji on the way.
    used = CC_NativeRibbonLabel(CStr(control.Id), units(0), 80)
    For i = 0 To used - 1
        label = label & ChrW(units(i))
    Next
    returnedVal = label
End Sub

Public Sub CC_OnCommandRepurpose(ByVal control As Object, ByRef cancelDefault As Variant)
    On Error Resume Next
    Dim rc As Long
    If CC_IsOff Then
        cancelDefault = False
        Exit Sub
    End If
    rc = CC_NativeCommandRepurpose(CStr(control.Id), control)
    cancelDefault = (rc <> 0)
End Sub

Public Sub CC_OnContextMenuAction(ByVal control As Object)
    On Error Resume Next
    If CC_IsOff Then
        CC_TellOff
        Exit Sub
    End If
    CC_NativeContextMenuAction CStr(control.Id), control
End Sub

' Empty on purpose: running any macro makes PowerPoint start a new undo step.
Public Sub CC_BeginUndoStep()
End Sub
