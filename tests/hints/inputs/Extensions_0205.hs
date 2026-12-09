{-# LANGUAGE StandaloneKindSignatures #-} 
type T :: (k -> Type) -> k -> Type 
data T m a = MkT (m a) (T Maybe (m a))
