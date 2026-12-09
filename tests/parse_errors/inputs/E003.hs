{-# LANGUAGE OverloadedRecordDot, LambdaCase, RecursiveDo #-}
module M where
f (do { x; y.z }) = 1
