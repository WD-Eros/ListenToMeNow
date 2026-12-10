// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'types.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$EngineEvent {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is EngineEvent);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'EngineEvent()';
}


}

/// @nodoc
class $EngineEventCopyWith<$Res>  {
$EngineEventCopyWith(EngineEvent _, $Res Function(EngineEvent) __);
}


/// Adds pattern-matching-related methods to [EngineEvent].
extension EngineEventPatterns on EngineEvent {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( EngineEvent_StateChanged value)?  stateChanged,TResult Function( EngineEvent_TrackChanged value)?  trackChanged,TResult Function( EngineEvent_Position value)?  position,TResult Function( EngineEvent_OutputChanged value)?  outputChanged,TResult Function( EngineEvent_QueueEnded value)?  queueEnded,TResult Function( EngineEvent_Error value)?  error,required TResult orElse(),}){
final _that = this;
switch (_that) {
case EngineEvent_StateChanged() when stateChanged != null:
return stateChanged(_that);case EngineEvent_TrackChanged() when trackChanged != null:
return trackChanged(_that);case EngineEvent_Position() when position != null:
return position(_that);case EngineEvent_OutputChanged() when outputChanged != null:
return outputChanged(_that);case EngineEvent_QueueEnded() when queueEnded != null:
return queueEnded(_that);case EngineEvent_Error() when error != null:
return error(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( EngineEvent_StateChanged value)  stateChanged,required TResult Function( EngineEvent_TrackChanged value)  trackChanged,required TResult Function( EngineEvent_Position value)  position,required TResult Function( EngineEvent_OutputChanged value)  outputChanged,required TResult Function( EngineEvent_QueueEnded value)  queueEnded,required TResult Function( EngineEvent_Error value)  error,}){
final _that = this;
switch (_that) {
case EngineEvent_StateChanged():
return stateChanged(_that);case EngineEvent_TrackChanged():
return trackChanged(_that);case EngineEvent_Position():
return position(_that);case EngineEvent_OutputChanged():
return outputChanged(_that);case EngineEvent_QueueEnded():
return queueEnded(_that);case EngineEvent_Error():
return error(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( EngineEvent_StateChanged value)?  stateChanged,TResult? Function( EngineEvent_TrackChanged value)?  trackChanged,TResult? Function( EngineEvent_Position value)?  position,TResult? Function( EngineEvent_OutputChanged value)?  outputChanged,TResult? Function( EngineEvent_QueueEnded value)?  queueEnded,TResult? Function( EngineEvent_Error value)?  error,}){
final _that = this;
switch (_that) {
case EngineEvent_StateChanged() when stateChanged != null:
return stateChanged(_that);case EngineEvent_TrackChanged() when trackChanged != null:
return trackChanged(_that);case EngineEvent_Position() when position != null:
return position(_that);case EngineEvent_OutputChanged() when outputChanged != null:
return outputChanged(_that);case EngineEvent_QueueEnded() when queueEnded != null:
return queueEnded(_that);case EngineEvent_Error() when error != null:
return error(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( PlaybackState state)?  stateChanged,TResult Function( int queueIndex,  TrackInfo track)?  trackChanged,TResult Function( int queueIndex,  int positionMs)?  position,TResult Function( OutputInfo output)?  outputChanged,TResult Function()?  queueEnded,TResult Function( EngineErrorKind kind,  String message,  int? queueIndex)?  error,required TResult orElse(),}) {final _that = this;
switch (_that) {
case EngineEvent_StateChanged() when stateChanged != null:
return stateChanged(_that.state);case EngineEvent_TrackChanged() when trackChanged != null:
return trackChanged(_that.queueIndex,_that.track);case EngineEvent_Position() when position != null:
return position(_that.queueIndex,_that.positionMs);case EngineEvent_OutputChanged() when outputChanged != null:
return outputChanged(_that.output);case EngineEvent_QueueEnded() when queueEnded != null:
return queueEnded();case EngineEvent_Error() when error != null:
return error(_that.kind,_that.message,_that.queueIndex);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( PlaybackState state)  stateChanged,required TResult Function( int queueIndex,  TrackInfo track)  trackChanged,required TResult Function( int queueIndex,  int positionMs)  position,required TResult Function( OutputInfo output)  outputChanged,required TResult Function()  queueEnded,required TResult Function( EngineErrorKind kind,  String message,  int? queueIndex)  error,}) {final _that = this;
switch (_that) {
case EngineEvent_StateChanged():
return stateChanged(_that.state);case EngineEvent_TrackChanged():
return trackChanged(_that.queueIndex,_that.track);case EngineEvent_Position():
return position(_that.queueIndex,_that.positionMs);case EngineEvent_OutputChanged():
return outputChanged(_that.output);case EngineEvent_QueueEnded():
return queueEnded();case EngineEvent_Error():
return error(_that.kind,_that.message,_that.queueIndex);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( PlaybackState state)?  stateChanged,TResult? Function( int queueIndex,  TrackInfo track)?  trackChanged,TResult? Function( int queueIndex,  int positionMs)?  position,TResult? Function( OutputInfo output)?  outputChanged,TResult? Function()?  queueEnded,TResult? Function( EngineErrorKind kind,  String message,  int? queueIndex)?  error,}) {final _that = this;
switch (_that) {
case EngineEvent_StateChanged() when stateChanged != null:
return stateChanged(_that.state);case EngineEvent_TrackChanged() when trackChanged != null:
return trackChanged(_that.queueIndex,_that.track);case EngineEvent_Position() when position != null:
return position(_that.queueIndex,_that.positionMs);case EngineEvent_OutputChanged() when outputChanged != null:
return outputChanged(_that.output);case EngineEvent_QueueEnded() when queueEnded != null:
return queueEnded();case EngineEvent_Error() when error != null:
return error(_that.kind,_that.message,_that.queueIndex);case _:
  return null;

}
}

}

/// @nodoc


class EngineEvent_StateChanged extends EngineEvent {
  const EngineEvent_StateChanged({required this.state}): super._();
  

 final  PlaybackState state;

/// Create a copy of EngineEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$EngineEvent_StateChangedCopyWith<EngineEvent_StateChanged> get copyWith => _$EngineEvent_StateChangedCopyWithImpl<EngineEvent_StateChanged>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is EngineEvent_StateChanged&&(identical(other.state, state) || other.state == state));
}


@override
int get hashCode {
    return Object.hash(runtimeType,state);
}

@override
String toString() {
    return 'EngineEvent.stateChanged(state: $state)';
}


}

/// @nodoc
abstract mixin class $EngineEvent_StateChangedCopyWith<$Res> implements $EngineEventCopyWith<$Res> {
  factory $EngineEvent_StateChangedCopyWith(EngineEvent_StateChanged value, $Res Function(EngineEvent_StateChanged) _then) = _$EngineEvent_StateChangedCopyWithImpl;
@useResult
$Res call({
 PlaybackState state
});




}
/// @nodoc
class _$EngineEvent_StateChangedCopyWithImpl<$Res>
    implements $EngineEvent_StateChangedCopyWith<$Res> {
  _$EngineEvent_StateChangedCopyWithImpl(this._self, this._then);

  final EngineEvent_StateChanged _self;
  final $Res Function(EngineEvent_StateChanged) _then;

/// Create a copy of EngineEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? state = null,}) {
  return _then(EngineEvent_StateChanged(
state: null == state ? _self.state : state // ignore: cast_nullable_to_non_nullable
as PlaybackState,
  ));
}


}

/// @nodoc


class EngineEvent_TrackChanged extends EngineEvent {
  const EngineEvent_TrackChanged({required this.queueIndex, required this.track}): super._();
  

 final  int queueIndex;
 final  TrackInfo track;

/// Create a copy of EngineEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$EngineEvent_TrackChangedCopyWith<EngineEvent_TrackChanged> get copyWith => _$EngineEvent_TrackChangedCopyWithImpl<EngineEvent_TrackChanged>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is EngineEvent_TrackChanged&&(identical(other.queueIndex, queueIndex) || other.queueIndex == queueIndex)&&(identical(other.track, track) || other.track == track));
}


@override
int get hashCode {
    return Object.hash(runtimeType,queueIndex,track);
}

@override
String toString() {
    return 'EngineEvent.trackChanged(queueIndex: $queueIndex, track: $track)';
}


}

/// @nodoc
abstract mixin class $EngineEvent_TrackChangedCopyWith<$Res> implements $EngineEventCopyWith<$Res> {
  factory $EngineEvent_TrackChangedCopyWith(EngineEvent_TrackChanged value, $Res Function(EngineEvent_TrackChanged) _then) = _$EngineEvent_TrackChangedCopyWithImpl;
@useResult
$Res call({
 int queueIndex, TrackInfo track
});




}
/// @nodoc
class _$EngineEvent_TrackChangedCopyWithImpl<$Res>
    implements $EngineEvent_TrackChangedCopyWith<$Res> {
  _$EngineEvent_TrackChangedCopyWithImpl(this._self, this._then);

  final EngineEvent_TrackChanged _self;
  final $Res Function(EngineEvent_TrackChanged) _then;

/// Create a copy of EngineEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? queueIndex = null,Object? track = null,}) {
  return _then(EngineEvent_TrackChanged(
queueIndex: null == queueIndex ? _self.queueIndex : queueIndex // ignore: cast_nullable_to_non_nullable
as int,track: null == track ? _self.track : track // ignore: cast_nullable_to_non_nullable
as TrackInfo,
  ));
}


}

/// @nodoc


class EngineEvent_Position extends EngineEvent {
  const EngineEvent_Position({required this.queueIndex, required this.positionMs}): super._();
  

 final  int queueIndex;
 final  int positionMs;

/// Create a copy of EngineEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$EngineEvent_PositionCopyWith<EngineEvent_Position> get copyWith => _$EngineEvent_PositionCopyWithImpl<EngineEvent_Position>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is EngineEvent_Position&&(identical(other.queueIndex, queueIndex) || other.queueIndex == queueIndex)&&(identical(other.positionMs, positionMs) || other.positionMs == positionMs));
}


@override
int get hashCode {
    return Object.hash(runtimeType,queueIndex,positionMs);
}

@override
String toString() {
    return 'EngineEvent.position(queueIndex: $queueIndex, positionMs: $positionMs)';
}


}

/// @nodoc
abstract mixin class $EngineEvent_PositionCopyWith<$Res> implements $EngineEventCopyWith<$Res> {
  factory $EngineEvent_PositionCopyWith(EngineEvent_Position value, $Res Function(EngineEvent_Position) _then) = _$EngineEvent_PositionCopyWithImpl;
@useResult
$Res call({
 int queueIndex, int positionMs
});




}
/// @nodoc
class _$EngineEvent_PositionCopyWithImpl<$Res>
    implements $EngineEvent_PositionCopyWith<$Res> {
  _$EngineEvent_PositionCopyWithImpl(this._self, this._then);

  final EngineEvent_Position _self;
  final $Res Function(EngineEvent_Position) _then;

/// Create a copy of EngineEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? queueIndex = null,Object? positionMs = null,}) {
  return _then(EngineEvent_Position(
queueIndex: null == queueIndex ? _self.queueIndex : queueIndex // ignore: cast_nullable_to_non_nullable
as int,positionMs: null == positionMs ? _self.positionMs : positionMs // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc


class EngineEvent_OutputChanged extends EngineEvent {
  const EngineEvent_OutputChanged({required this.output}): super._();
  

 final  OutputInfo output;

/// Create a copy of EngineEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$EngineEvent_OutputChangedCopyWith<EngineEvent_OutputChanged> get copyWith => _$EngineEvent_OutputChangedCopyWithImpl<EngineEvent_OutputChanged>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is EngineEvent_OutputChanged&&(identical(other.output, output) || other.output == output));
}


@override
int get hashCode {
    return Object.hash(runtimeType,output);
}

@override
String toString() {
    return 'EngineEvent.outputChanged(output: $output)';
}


}

/// @nodoc
abstract mixin class $EngineEvent_OutputChangedCopyWith<$Res> implements $EngineEventCopyWith<$Res> {
  factory $EngineEvent_OutputChangedCopyWith(EngineEvent_OutputChanged value, $Res Function(EngineEvent_OutputChanged) _then) = _$EngineEvent_OutputChangedCopyWithImpl;
@useResult
$Res call({
 OutputInfo output
});




}
/// @nodoc
class _$EngineEvent_OutputChangedCopyWithImpl<$Res>
    implements $EngineEvent_OutputChangedCopyWith<$Res> {
  _$EngineEvent_OutputChangedCopyWithImpl(this._self, this._then);

  final EngineEvent_OutputChanged _self;
  final $Res Function(EngineEvent_OutputChanged) _then;

/// Create a copy of EngineEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? output = null,}) {
  return _then(EngineEvent_OutputChanged(
output: null == output ? _self.output : output // ignore: cast_nullable_to_non_nullable
as OutputInfo,
  ));
}


}

/// @nodoc


class EngineEvent_QueueEnded extends EngineEvent {
  const EngineEvent_QueueEnded(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is EngineEvent_QueueEnded);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'EngineEvent.queueEnded()';
}


}




/// @nodoc


class EngineEvent_Error extends EngineEvent {
  const EngineEvent_Error({required this.kind, required this.message, this.queueIndex}): super._();
  

 final  EngineErrorKind kind;
 final  String message;
 final  int? queueIndex;

/// Create a copy of EngineEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$EngineEvent_ErrorCopyWith<EngineEvent_Error> get copyWith => _$EngineEvent_ErrorCopyWithImpl<EngineEvent_Error>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is EngineEvent_Error&&(identical(other.kind, kind) || other.kind == kind)&&(identical(other.message, message) || other.message == message)&&(identical(other.queueIndex, queueIndex) || other.queueIndex == queueIndex));
}


@override
int get hashCode {
    return Object.hash(runtimeType,kind,message,queueIndex);
}

@override
String toString() {
    return 'EngineEvent.error(kind: $kind, message: $message, queueIndex: $queueIndex)';
}


}

/// @nodoc
abstract mixin class $EngineEvent_ErrorCopyWith<$Res> implements $EngineEventCopyWith<$Res> {
  factory $EngineEvent_ErrorCopyWith(EngineEvent_Error value, $Res Function(EngineEvent_Error) _then) = _$EngineEvent_ErrorCopyWithImpl;
@useResult
$Res call({
 EngineErrorKind kind, String message, int? queueIndex
});




}
/// @nodoc
class _$EngineEvent_ErrorCopyWithImpl<$Res>
    implements $EngineEvent_ErrorCopyWith<$Res> {
  _$EngineEvent_ErrorCopyWithImpl(this._self, this._then);

  final EngineEvent_Error _self;
  final $Res Function(EngineEvent_Error) _then;

/// Create a copy of EngineEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? kind = null,Object? message = null,Object? queueIndex = freezed,}) {
  return _then(EngineEvent_Error(
kind: null == kind ? _self.kind : kind // ignore: cast_nullable_to_non_nullable
as EngineErrorKind,message: null == message ? _self.message : message // ignore: cast_nullable_to_non_nullable
as String,queueIndex: freezed == queueIndex ? _self.queueIndex : queueIndex // ignore: cast_nullable_to_non_nullable
as int?,
  ));
}


}

// dart format on
